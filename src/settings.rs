//! What the person has chosen, kept in a small text file next to the log.
//! Owner: stage 5.
//! Start with Windows is not here: Windows itself remembers that (see startup.rs).

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::live::Source;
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

/// Which graphics card draws, in a PC with more than one.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Card {
    /// The fastest, and the most frugal one while unplugged.
    #[default]
    Automatic,
    /// Always the one from NVIDIA or AMD.
    Fast,
    Saving,
}

impl Card {
    /// Never `Automatic`.
    pub fn now(self, on_battery: bool) -> Card {
        match self {
            Card::Automatic if on_battery => Card::Saving,
            Card::Automatic => Card::Fast,
            chosen => chosen,
        }
    }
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
    /// Stand still on a monitor that is hidden behind windows.
    pub pause_covered: bool,
    pub monitors: Monitors,
    pub card: Card,
    pub lock_screen: bool,
    /// Where the weather comes from.
    pub source: Source,
    /// Install new versions without being asked.
    pub updates: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            location: Location::Automatic,
            battery: Battery::Still,
            lightning: true,
            pause_covered: true,
            monitors: Monitors::Span,
            card: Card::Automatic,
            lock_screen: false,
            source: Source::Standard,
            updates: true,
        }
    }
}

/// The settings of this run, and what is still to be done about the file.
#[derive(Default)]
struct Kept {
    settings: Settings,
    /// The file is there but could not be read, so what it says is not known.
    unread: bool,
    unsaved: bool,
}

static CURRENT: Mutex<Option<Kept>> = Mutex::new(None);

impl Kept {
    fn open(path: &Path) -> Kept {
        // Virus scanners and backups hold a file for a moment.
        for _ in 0..5 {
            if let Ok(settings) = load(path) {
                return Kept { settings, ..Kept::default() };
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        crate::log::write("settings could not be read yet, will keep trying");
        Kept { unread: true, ..Kept::default() }
    }

    /// Does what could not be done before. Never writes over a file it could not read.
    fn catch_up(&mut self, path: &Path) -> std::io::Result<()> {
        if self.unread {
            let saved = load(path)?;
            self.settings = std::mem::take(&mut self.settings).over(saved);
            self.unread = false;
        }
        if self.unsaved {
            save(path, &self.settings)?;
            self.unsaved = false;
        }
        Ok(())
    }

    fn change(&mut self, path: &Path, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        let _ = self.catch_up(path);
        let before = self.settings.clone();
        change(&mut self.settings);
        self.unsaved |= self.settings != before;
        self.catch_up(path)
    }
}

impl Settings {
    /// The settings as they are now. Reads the file only the first time.
    pub fn load() -> Settings {
        kept().get_or_insert_with(|| Kept::open(&path())).settings.clone()
    }

    /// What was changed here before the file could be read, on top of what the file says.
    fn over(self, saved: Settings) -> Settings {
        let default = Settings::default();
        fn pick<T: PartialEq>(here: T, default: T, saved: T) -> T {
            if here == default { saved } else { here }
        }
        Settings {
            location: pick(self.location, default.location, saved.location),
            battery: pick(self.battery, default.battery, saved.battery),
            lightning: pick(self.lightning, default.lightning, saved.lightning),
            pause_covered: pick(self.pause_covered, default.pause_covered, saved.pause_covered),
            lock_screen: pick(self.lock_screen, default.lock_screen, saved.lock_screen),
            monitors: pick(self.monitors, default.monitors, saved.monitors),
            card: pick(self.card, default.card, saved.card),
            source: pick(self.source, default.source, saved.source),
            updates: pick(self.updates, default.updates, saved.updates),
        }
    }

    /// The city picked by hand. None means ask Windows for the location.
    pub fn place(&self) -> Option<Place> {
        match self.location {
            Location::Automatic => None,
            Location::City { latitude, longitude, .. } => Some(Place { latitude, longitude }),
        }
    }
}

/// Changes the settings and saves them. If saving fails the change still applies, and
/// [`catch_up`] tries again.
pub fn update(change: impl FnOnce(&mut Settings)) {
    let mut kept = kept();
    let kept = kept.get_or_insert_with(|| Kept::open(&path()));
    if let Err(error) = kept.change(&path(), change) {
        crate::log::write(&format!("settings not saved yet, will keep trying: {error}"));
    }
}

/// Reads or saves the file if that failed before. Call it now and then; it costs nothing
/// when all is well.
pub fn catch_up() {
    if let Some(kept) = kept().as_mut().filter(|k| k.unread || k.unsaved) {
        if kept.catch_up(&path()).is_ok() {
            crate::log::write("settings file is in order again");
        }
    }
}

fn kept() -> MutexGuard<'static, Option<Kept>> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn path() -> PathBuf {
    crate::log::path().with_file_name("settings.txt")
}

fn load(path: &Path) -> std::io::Result<Settings> {
    match fs::read(path) {
        Ok(text) => Ok(parse(&String::from_utf8_lossy(&text))),
        // A first run.
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error),
    }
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
    text += if settings.pause_covered { "covered = pause\n" } else { "covered = run\n" };
    text += match settings.monitors {
        Monitors::Span => "monitors = span\n",
        Monitors::Each => "monitors = each\n",
    };
    text += match settings.card {
        Card::Automatic => "graphics = automatic\n",
        Card::Fast => "graphics = fast\n",
        Card::Saving => "graphics = saving\n",
    };
    text += if settings.lock_screen { "lock_screen = on\n" } else { "lock_screen = off\n" };
    text += if settings.updates { "updates = on\n" } else { "updates = off\n" };
    match &settings.source {
        Source::Standard => text += "weather = standard\n",
        Source::Backup => text += "weather = backup\n",
        Source::Other(address) => text += &format!("weather = {address}\n"),
    }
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
            ("covered", "pause") => settings.pause_covered = true,
            ("covered", "run") => settings.pause_covered = false,
            ("monitors", "span") => settings.monitors = Monitors::Span,
            ("monitors", "each") => settings.monitors = Monitors::Each,
            ("graphics", "automatic") => settings.card = Card::Automatic,
            ("graphics", "fast") => settings.card = Card::Fast,
            ("graphics", "saving") => settings.card = Card::Saving,
            ("lock_screen", "on") => settings.lock_screen = true,
            ("lock_screen", "off") => settings.lock_screen = false,
            ("updates", "on") => settings.updates = true,
            ("updates", "off") => settings.updates = false,
            ("weather", "standard") => settings.source = Source::Standard,
            ("weather", "backup") => settings.source = Source::Backup,
            ("weather", _) => settings.source = Source::read(value).unwrap_or_default(),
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
            pause_covered: false,
            monitors: Monitors::Each,
            card: Card::Saving,
            lock_screen: true,
            source: Source::Other("https://nas.example.com:8443/v1/forecast?apikey=a=b&x=1".into()),
            updates: false,
        };
        assert_eq!(parse(&format(&settings)), settings);
        assert_eq!(parse(&format(&Settings::default())), Settings::default());
        let backup = Settings { source: Source::Backup, ..Settings::default() };
        assert_eq!(parse(&format(&backup)), backup);
        assert_eq!(parse("weather = no such thing"), Settings::default());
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

    /// A folder in the file's place cannot be read or replaced, like a file that is locked.
    #[test]
    fn a_locked_file_is_not_overwritten_and_changes_are_kept() {
        let folder = std::env::temp_dir().join(format!("wx-locked-{}", std::process::id()));
        let path = folder.join("settings.txt");
        fs::create_dir_all(path.join("in the way")).unwrap();
        let mut kept = Kept::open(&path);
        assert!(kept.unread && kept.settings == Settings::default());
        assert!(kept.change(&path, |s| s.lightning = false).is_err());
        assert!(!kept.settings.lightning, "applies anyway");

        fs::remove_dir_all(&path).unwrap();
        fs::write(&path, "location = 45.5, -122.7, Portland\nlightning = on\n").unwrap();
        kept.catch_up(&path).unwrap();
        assert!(kept.settings.place().is_some() && !kept.settings.lightning);
        assert_eq!(load(&path).unwrap(), kept.settings, "both reached the file");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn saving_replaces_the_old_file() {
        let path = std::env::temp_dir().join(format!("wx-{}", std::process::id())).join("s.txt");
        let changed = Settings { lightning: false, ..Settings::default() };
        save(&path, &Settings::default()).unwrap();
        save(&path, &changed).unwrap();
        assert_eq!(load(&path).unwrap(), changed);
        // Saved by an editor that doesn't write UTF-8: only the name suffers.
        fs::write(&path, b"location = -23.5, -46.6, S\xe3o Paulo\nunplugged = full\n").unwrap();
        assert_eq!(load(&path).unwrap().battery, Battery::Full);
        assert!(load(&path).unwrap().place().is_some());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(load(&path).unwrap(), Settings::default());
    }
}
