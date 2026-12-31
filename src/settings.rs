//! What the person has chosen, kept in a small text file next to the log.
//! Owner: stage 5.
//! Start with Windows is not here: Windows itself remembers that (see startup.rs).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::state::Place;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Location {
    /// Ask Windows where the PC is.
    #[default]
    Automatic,
    City { name: String, latitude: f64, longitude: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Battery {
    Full,
    Slower,
    /// Freeze when unplugged, move again when the charger is back.
    #[default]
    Still,
}

/// How the sky uses several monitors.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Monitors {
    /// One picture across all of them.
    #[default]
    Span,
    /// A whole sky on each.
    Each,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub location: Location,
    pub battery: Battery,
    pub lightning: bool,
    pub monitors: Monitors,
    pub lock_screen: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            location: Location::Automatic,
            battery: Battery::Still,
            lightning: true,
            monitors: Monitors::Span,
            lock_screen: false,
        }
    }
}

static CURRENT: Mutex<Option<Settings>> = Mutex::new(None);

impl Settings {
    /// The settings as they are now. Reads the file only the first time.
    pub fn load() -> Settings {
        CURRENT.lock().unwrap().get_or_insert_with(|| load(&path())).clone()
    }

    /// The city picked by hand. None means ask Windows for the location.
    pub fn place(&self) -> Option<Place> {
        match self.location {
            Location::Automatic => None,
            Location::City { latitude, longitude, .. } => Some(Place { latitude, longitude }),
        }
    }
}

/// Changes the settings and saves them. A failed save is logged; the change still applies.
pub fn update(change: impl FnOnce(&mut Settings)) {
    let mut current = CURRENT.lock().unwrap();
    let settings = current.get_or_insert_with(|| load(&path()));
    let before = settings.clone();
    change(settings);
    if *settings != before {
        if let Err(error) = save(&path(), settings) {
            crate::log::write(&format!("settings not saved: {error}"));
        }
    }
}

fn path() -> PathBuf {
    crate::log::path().with_file_name("settings.txt")
}

fn load(path: &Path) -> Settings {
    // A missing file is a first run.
    fs::read(path).map(|text| parse(&String::from_utf8_lossy(&text))).unwrap_or_default()
}

fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Written aside and swapped in, so a crash or power cut never leaves half a file.
    let new = path.with_extension("new");
    let mut file = fs::File::create(&new)?;
    file.write_all(format(settings).as_bytes())?;
    // Without this the new name can reach the disk before the text does.
    file.sync_all()?;
    drop(file);
    fs::rename(&new, path)
}

fn format(settings: &Settings) -> String {
    let mut text = String::new();
    match &settings.location {
        Location::Automatic => text += "location = automatic\n",
        Location::City { name, latitude, longitude } => {
            let name = name.replace(['\r', '\n'], " ");
            text += &format!("location = {latitude}, {longitude}, {name}\n");
        }
    }
    text += match settings.battery {
        Battery::Full => "unplugged = full\n",
        Battery::Slower => "unplugged = slower\n",
        Battery::Still => "unplugged = still\n",
    };
    text += if settings.lightning { "lightning = on\n" } else { "lightning = off\n" };
    text += match settings.monitors {
        Monitors::Span => "monitors = span\n",
        Monitors::Each => "monitors = each\n",
    };
    text += if settings.lock_screen { "lock_screen = on\n" } else { "lock_screen = off\n" };
    text
}

/// Anything missing or unreadable keeps its default, so a damaged file is never fatal.
fn parse(text: &str) -> Settings {
    let mut settings = Settings::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        match (key.trim(), value) {
            ("location", _) => settings.location = city(value).unwrap_or_default(),
            ("unplugged", "full") => settings.battery = Battery::Full,
            ("unplugged", "slower") => settings.battery = Battery::Slower,
            ("unplugged", "still") => settings.battery = Battery::Still,
            ("lightning", "on") => settings.lightning = true,
            ("lightning", "off") => settings.lightning = false,
            ("monitors", "span") => settings.monitors = Monitors::Span,
            ("monitors", "each") => settings.monitors = Monitors::Each,
            ("lock_screen", "on") => settings.lock_screen = true,
            ("lock_screen", "off") => settings.lock_screen = false,
            _ => {}
        }
    }
    settings
}

fn city(value: &str) -> Option<Location> {
    let mut parts = value.splitn(3, ',').map(str::trim);
    let latitude: f64 = parts.next()?.parse().ok()?;
    let longitude: f64 = parts.next()?.parse().ok()?;
    let name = parts.next().filter(|name| !name.is_empty())?.to_string();
    let valid = (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude);
    valid.then_some(Location::City { name, latitude, longitude })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let settings = Settings {
            location: Location::City {
                name: "Portland, Oregon, United States".into(),
                latitude: 45.52345,
                longitude: -122.67621,
            },
            battery: Battery::Full,
            lightning: false,
            monitors: Monitors::Each,
            lock_screen: true,
        };
        assert_eq!(parse(&format(&settings)), settings);
        assert_eq!(parse(&format(&Settings::default())), Settings::default());
    }

    #[test]
    fn damage_falls_back_to_defaults_line_by_line() {
        let text = "location = 95, 10, Nowhere\nunplugged = slower\r\nlightning = maybe\n???";
        let expected = Settings { battery: Battery::Slower, ..Settings::default() };
        assert_eq!(parse(text), expected);
        // The name this had when "slower" was the default and got saved with everything else.
        assert_eq!(parse("battery = slower"), Settings::default());
        assert_eq!(parse("location = NaN, 0, X"), Settings::default());
    }

    #[test]
    fn saving_replaces_the_old_file() {
        let path = std::env::temp_dir().join(format!("wx-{}", std::process::id())).join("s.txt");
        let changed = Settings { lightning: false, ..Settings::default() };
        save(&path, &Settings::default()).unwrap();
        save(&path, &changed).unwrap();
        assert_eq!(load(&path), changed);
        // Saved by an editor that doesn't write UTF-8: only the name suffers.
        fs::write(&path, b"location = -23.5, -46.6, S\xe3o Paulo\nunplugged = full\n").unwrap();
        assert_eq!(load(&path).battery, Battery::Full);
        assert!(load(&path).place().is_some());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(load(&path), Settings::default());
    }
}
