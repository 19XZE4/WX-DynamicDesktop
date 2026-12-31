//! Live local weather: where the PC is, what the sky is doing there, and a saved copy for
//! when there is no connection. Owner: stage 4.
//!
//! Nothing here runs on its own. Asking for the weather is what starts a fetch when one is
//! due, so while the wallpaper is paused the network is left alone too.

mod air;
mod clouds;
mod forecast;
mod http;
mod known;
mod location;
mod search;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::Settings;
use crate::state::{Conditions, Place};
use forecast::Forecast;
use known::{Job, Known, NoPlace, Outcome};
use location::Found;
#[cfg_attr(not(windows), allow(unused_imports))]
pub use search::{search, City};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    /// When the forecast was fetched, in seconds since 1970.
    pub updated: Option<f64>,
    pub problem: Option<Problem>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    /// Windows can't or may not say where the PC is; the person can pick a city instead.
    LocationOff,
    /// The last fetch failed. The saved forecast is showing, or a clear sky without one.
    Offline,
}

/// The service the app is using now: what `status` and `refresh` talk about, and the only
/// one allowed to save.
static CURRENT: Mutex<Option<Live>> = Mutex::new(None);

/// How the live weather is doing, for the tray menu.
pub fn status() -> Status {
    lock(&CURRENT).as_ref().map(|live| lock(&live.known).status()).unwrap_or_default()
}

/// Fetches again with the next frame instead of waiting until it is due.
#[allow(dead_code)] // Until the tray offers it.
pub fn refresh() {
    if let Some(live) = lock(&CURRENT).as_ref() {
        lock(&live.known).refresh();
    }
}

#[derive(Clone)]
pub struct Live {
    known: Arc<Mutex<Known>>,
    file: PathBuf,
}

impl Live {
    /// Called at startup, and again whenever the settings change. Starts from the saved
    /// forecast if it fits, so the first frame is right. An earlier service is replaced,
    /// and whatever it was still fetching is ignored.
    pub fn start(settings: &Settings) -> Live {
        let folder = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("WX-DynamicDesktop");
        Live::start_in(&folder, settings.place())
    }

    fn start_in(folder: &Path, city: Option<Place>) -> Live {
        let file = folder.join("weather.json");
        // Held while reading, so an earlier service can't be halfway through saving.
        let mut current = lock(&CURRENT);
        let saved = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        let known = Known::new(city, location::guess(), saved.as_ref());
        let live = Live { known: Arc::new(Mutex::new(known)), file };
        *current = Some(live.clone());
        live
    }

    /// Best known location. Before there is one, a guess from the time zone.
    pub fn place(&self) -> Place {
        lock(&self.known).place()
    }

    /// The forecast for this moment, already interpolated between hours.
    pub fn conditions(&self, unix: f64) -> Conditions {
        let (conditions, job) = {
            let mut known = lock(&self.known);
            (known.conditions(unix), known.due(clock()))
        };
        if let Some(job) = job {
            let live = self.clone();
            let thread = std::thread::Builder::new().name("weather".into());
            if let Err(error) = thread.spawn(move || live.finish(fetch(&job))) {
                note(&format!("could not start a fetch: {error}"));
                let place = Err(NoPlace::Unknown);
                self.finish(Outcome { place, located: false, forecast: None });
            }
        }
        conditions
    }

    fn finish(&self, outcome: Outcome) {
        let current = lock(&CURRENT);
        if !current.as_ref().is_some_and(|live| Arc::ptr_eq(&live.known, &self.known)) {
            return;
        }
        if matches!(outcome.place, Err(NoPlace::Denied)) {
            // It holds where the PC was, and the next start would go by it.
            let _ = std::fs::remove_file(&self.file);
        }
        let saved = lock(&self.known).finish(outcome, clock());
        if let Some(saved) = saved {
            if let Err(error) = save(&self.file, &saved.to_string()) {
                note(&format!("forecast not saved: {error}"));
            }
        }
    }
}

fn fetch(job: &Job) -> Outcome {
    let mut located = false;
    let place = if job.locate {
        match location::find() {
            Found::At(place) => {
                located = true;
                // About 1 km: plenty for weather, and all that ever leaves the PC.
                let round = |v: f64| (v * 100.0).round() / 100.0;
                Ok(Place {
                    latitude: round(place.latitude),
                    longitude: round(place.longitude),
                })
            }
            Found::Denied => {
                note("Windows says no to location");
                Err(NoPlace::Denied)
            }
            Found::Failed(error) => {
                note(&format!("location not found: {error}"));
                job.place.ok_or(NoPlace::Unknown)
            }
        }
    } else {
        job.place.ok_or(NoPlace::Unknown)
    };
    let forecast = place.as_ref().ok().and_then(|place| {
        let reply = http::get(forecast::HOST, &forecast::path(place)).and_then(|body| {
            let mut json: serde_json::Value =
                serde_json::from_str(&body).map_err(|e| e.to_string())?;
            // Without it there is only no smoke or dust, so the weather still counts.
            let air = http::get(air::HOST, &air::path(place))
                .and_then(|body| serde_json::from_str(&body).map_err(|e| e.to_string()));
            match air {
                Ok(air) if json.is_object() => json["air"] = air,
                Ok(_) => {}
                Err(error) => note(&format!("no air quality: {error}")),
            }
            let forecast = Forecast::parse(&json)?;
            Ok((json, forecast))
        });
        reply
            .inspect(|_| note("forecast updated"))
            .inspect_err(|error| note(&format!("no forecast: {error}")))
            .ok()
    });
    Outcome { place, located, forecast }
}

/// Written beside the old copy and swapped in, so a crash can't leave half a file.
fn save(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, file)
}

/// Always CURRENT before a service's own lock, never the other way round.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn note(line: &str) {
    #[cfg(all(windows, not(test)))]
    crate::log::write(&format!("weather: {line}"));
    #[cfg(any(test, not(windows)))]
    println!("weather: {line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("wx-{name}-{}", std::process::id()))
    }

    #[test]
    fn saves_over_an_old_copy() {
        let folder = folder("save");
        let file = folder.join("weather.json");
        save(&file, "old").unwrap();
        save(&file, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_refusal_and_a_change_of_city_leave_nothing_behind() {
        let folder = folder("refused");
        let file = folder.join("weather.json");
        let leeds = Place { latitude: 53.8, longitude: -1.55 };
        let fetched = || {
            let hour = (clock() / 3600.0).floor() * 3600.0;
            let json = serde_json::json!({ "hourly": { "time": [hour, hour + 3600.0], "weather_code": [3, 3] } });
            let forecast = Forecast::parse(&json).unwrap();
            Outcome { place: Ok(leeds), located: true, forecast: Some((json, forecast)) }
        };
        let live = Live::start_in(&folder, None);
        live.finish(fetched());
        assert_eq!(Live::start_in(&folder, None).place(), leeds, "remembered after a restart");

        let live = Live::start_in(&folder, None);
        live.finish(Outcome { place: Err(NoPlace::Denied), located: false, forecast: None });
        assert!(!file.exists(), "the refused location is still on disk");
        assert_eq!(Live::start_in(&folder, None).place(), location::guess());

        // A fetch that was under way when a city was picked must not bring the old place back.
        let old = Live::start_in(&folder, None);
        let oslo = Place { latitude: 59.9, longitude: 10.7 };
        let live = Live::start_in(&folder, Some(oslo));
        old.finish(fetched());
        assert_eq!((live.place(), status(), file.exists()), (oslo, Status::default(), false));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Needs the internet and Windows: `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn fetches_for_real_and_starts_from_the_saved_copy() {
        let folder = folder("live");
        let leeds = Some(Place { latitude: 53.8, longitude: -1.55 });
        let replaced = Live::start_in(&folder, None);
        let live = Live::start_in(&folder, leeds);
        replaced.finish(Outcome { place: Ok(replaced.place()), located: true, forecast: None });
        assert_eq!(status(), Status::default(), "a replaced service is ignored");
        for _ in 0..60 {
            println!("{:?}", live.conditions(clock()));
            if status() != Status::default() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let fetched = status();
        assert!(fetched.updated.is_some() && fetched.problem.is_none(), "{fetched:?}");
        println!("{:?}", live.conditions(clock()));

        Live::start_in(&folder, leeds);
        assert!((status().updated.unwrap() - fetched.updated.unwrap()).abs() < 0.01);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A build machine has no location to give, so this only shows that asking is safe.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn asks_windows_for_the_location() {
        println!("guess: {:?}", location::guess());
        match location::find() {
            Found::At(_) => println!("found"),
            Found::Denied => println!("denied"),
            Found::Failed(error) => println!("failed: {error}"),
        }
    }
}
