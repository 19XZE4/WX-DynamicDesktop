//! Live local weather: where the PC is, what the sky is doing there, and a saved copy for
//! when there is no connection. Owner: stage 4.
//!
//! Nothing here runs on its own. Asking for the weather is what starts a fetch when one is
//! due, so while the wallpaper is paused the network is left alone too.

mod air;
mod clouds;
mod forecast;
pub mod http;
mod ip;
mod known;
mod location;
mod met;
mod search;
mod source;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::settings::Settings;
use crate::state::{Conditions, Place};
use forecast::Forecast;
use known::{Fresh, Job, Known, NoPlace, Outcome, Trouble};
use location::Found;
#[cfg_attr(not(windows), allow(unused_imports))]
pub use search::{search, City};
#[cfg_attr(not(windows), allow(unused_imports))]
pub use source::{check, Source};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    /// When the forecast was fetched, in seconds since 1970.
    pub updated: Option<f64>,
    pub problem: Option<Problem>,
    /// The place is only about right, because Windows doesn't say.
    pub rough: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    /// Windows can't or may not say where the PC is; the person can pick a city instead.
    LocationOff,
    /// The last fetch failed. The saved forecast is showing, or a clear sky without one.
    Offline,
    /// The chosen source doesn't answer, and another one stands in for it.
    Source,
}

/// The service the app is using now: what `status` and `refresh` talk about, and the only
/// one allowed to save.
static CURRENT: Mutex<Option<Live>> = Mutex::new(None);
/// Held while writing to the disk, which can be slow. Only fetches ever wait for it, never
/// the drawing or the menu.
static SAVING: Mutex<()> = Mutex::new(());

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
        let live = Live::start_in(&folder, settings.place());
        lock(&live.known).choose(settings.source.clone());
        live
    }

    fn start_in(folder: &Path, city: Option<Place>) -> Live {
        let file = folder.join("weather.json");
        let saved = read(&file);
        let known = Known::new(city, location::guess(), saved.as_ref());
        let live = Live { known: Arc::new(Mutex::new(known)), file };
        *lock(&CURRENT) = Some(live.clone());
        live
    }

    /// Changes where the weather comes from. What is known already goes on showing until the
    /// new source answers.
    pub fn use_source(&self, source: &Source) {
        note(&format!("source is now {}", source.name()));
        lock(&self.known).use_source(source.clone());
    }

    /// Best known location. Before there is one, a guess from the time zone.
    pub fn place(&self) -> Place {
        lock(&self.known).place()
    }

    /// The forecast for this moment, already interpolated between hours.
    pub fn conditions(&self, unix: f64) -> Conditions {
        let (conditions, job, id) = {
            let mut known = lock(&self.known);
            (known.conditions(unix), known.due(clock()), known.fetch())
        };
        if let Some(job) = job {
            let live = self.clone();
            let thread = std::thread::Builder::new().name("weather".into());
            if let Err(error) = thread.spawn(move || live.finish(id, fetch(&job, &live.file))) {
                note(&format!("could not start a fetch: {error}"));
                let forecast = Err(Trouble::NoAnswer);
                let nothing = Outcome { place: Err(NoPlace::Unknown), located: false, rough: false, forecast };
                lock(&self.known).finish(nothing, clock());
            }
        }
        conditions
    }

    /// Whether this is still the service in use, and not one from before a change of city.
    fn is_current(&self) -> bool {
        lock(&CURRENT).as_ref().is_some_and(|live| Arc::ptr_eq(&live.known, &self.known))
    }

    /// Runs on the fetch's own thread, because it writes to the disk.
    fn finish(&self, id: u64, outcome: Outcome) {
        let saving = lock(&SAVING);
        if !self.is_current() {
            return;
        }
        let refused = matches!(outcome.place, Err(NoPlace::Denied));
        let guess = outcome.place.is_err().then(location::guess);
        let saved = {
            let mut known = lock(&self.known);
            if !known.expects(id) {
                return;
            }
            if let Some(guess) = guess {
                known.guess_again(guess);
            }
            // The internet address only takes over from Windows when Windows says no.
            if refused || outcome.rough && !known.rough() {
                // It holds where the PC was, and the next start would go by it.
                let _ = std::fs::remove_file(&self.file);
            }
            known.finish(outcome, clock())
        };
        if let Some(saved) = saved {
            if let Err(error) = save(&self.file, &saved.to_string()) {
                note(&format!("forecast not saved: {error}"));
            }
        }
        drop(saving);
    }
}

/// How long the weather waits for the air quality, once it is here itself.
const AIR_WAIT: Duration = Duration::from_secs(8);

/// Runs `get` beside whatever comes next, so that a server that hangs holds nothing up.
fn beside(get: impl FnOnce() -> Result<Value, String> + Send + 'static) -> Receiver<Result<Value, String>> {
    let (send, answer) = channel();
    // Should no thread start, the other end finds nobody there.
    let _ = std::thread::Builder::new().name("air".into()).spawn(move || send.send(get()));
    answer
}

/// The new air quality, or else what the saved forecast has for this place. Those hours are
/// days ahead, and it has no say in the hours it doesn't cover.
fn air_quality(answer: Option<Receiver<Result<Value, String>>>, wait: Duration, file: &Path, place: &Place) -> Option<Value> {
    // The source has none.
    let answer = answer?;
    let why = match answer.recv_timeout(wait) {
        Ok(Ok(air)) if air["hourly"]["time"].is_array() => return Some(air),
        Ok(Ok(_)) => "the answer has no hours".into(),
        Ok(Err(error)) => error,
        Err(_) => "no answer in time".into(),
    };
    note(&format!("no air quality: {why}"));
    let mut saved: Value = read(file)?;
    let there = Place { latitude: saved["latitude"].as_f64()?, longitude: saved["longitude"].as_f64()? };
    let air = saved["forecast"]["air"].take();
    (known::nearby(there, *place) && air.is_object()).then_some(air)
}

/// The saved forecast, unless it is missing or damaged. A few tens of kilobytes normally.
fn read(file: &Path) -> Option<serde_json::Value> {
    if std::fs::metadata(file).ok()?.len() > 4 << 20 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Whether there is such a place on Earth.
fn real(place: Place) -> bool {
    place.latitude.abs() <= 90.0 && place.longitude.abs() <= 180.0
}

/// How long Windows may take while there is nothing to show yet. Its question can be on the
/// screen for as long as the person likes, and the weather need not wait for that.
const FIRST: Duration = Duration::from_secs(4);
const LATER: Duration = Duration::from_secs(45);

/// Where to fetch for, whether anybody just said so, and whether it was not Windows.
fn locate(job: &Job, ask: impl FnOnce(Duration) -> Found, by_address: impl FnOnce() -> Option<Place>) -> (Result<Place, NoPlace>, bool, bool) {
    if !job.locate {
        return (job.place.ok_or(NoPlace::Unknown), false, job.rough);
    }
    let known = job.place.filter(|_| !job.rough);
    let missing = match ask(if known.is_some() { LATER } else { FIRST }) {
        Found::At(place) => return (Ok(round(place)), true, false),
        Found::Denied => {
            note("Windows says no to location");
            NoPlace::Denied
        }
        Found::Failed(error) => {
            note(&format!("location not found: {error}"));
            // Windows knew it before, and better than anybody else would.
            if let Some(place) = known {
                return (Ok(place), false, false);
            }
            NoPlace::Unknown
        }
    };
    match by_address() {
        Some(place) => (Ok(round(place)), true, true),
        None => (job.place.filter(|_| job.rough).ok_or(missing), false, job.rough),
    }
}

/// About 1 km: plenty for weather, and all that ever leaves the PC.
fn round(place: Place) -> Place {
    let round = |v: f64| (v * 100.0).round() / 100.0;
    Place { latitude: round(place.latitude), longitude: round(place.longitude) }
}

fn fetch(job: &Job, file: &Path) -> Outcome {
    let ask = |patience| location::find(patience, refresh);
    let (place, located, rough) = locate(job, ask, || ip::find(location::guess()));
    let forecast = match &place {
        Ok(place) => forecast_for(place, job, file).map_err(|error| {
            note(&format!("no forecast: {error}"));
            match error {
                http::Error::NoAnswer(_) | http::Error::Unreadable(_) => Trouble::NoAnswer,
                http::Error::Refused(_) | http::Error::Denied(_) => Trouble::Refused,
            }
        }),
        Err(_) => Err(Trouble::NoAnswer),
    };
    if forecast.is_ok() {
        note("forecast updated");
    }
    Outcome { place, located, rough, forecast }
}

/// Asks the chosen source, and if need be the one that stands in for it.
fn forecast_for(place: &Place, job: &Job, file: &Path) -> Result<Fresh, http::Error> {
    let first = forecast_from(&job.source, place, file);
    let Err(error) = first else { return first };
    if !job.stand_in {
        return Err(error);
    }
    let other = job.source.stand_in();
    match forecast_from(&other, place, file) {
        Ok(fresh) => {
            note(&format!("{error}; using {} for now", other.name()));
            Ok(Fresh { borrowed: true, ..fresh })
        }
        Err(also) => {
            note(&format!("{} doesn't help either: {also}", other.name()));
            Err(error)
        }
    }
}

fn forecast_from(source: &Source, place: &Place, file: &Path) -> Result<Fresh, http::Error> {
    let air = source.air(place).map(|url| {
        beside(move || {
            let answer = http::get(&url).map_err(|e| e.to_string())?;
            serde_json::from_str(&answer.body).map_err(|e| e.to_string())
        })
    });
    let source::Answer { mut reply, ahead } = source.ask(place)?;
    // Without it there is only no smoke or dust, so the weather still counts.
    if let Some(air) = air_quality(air, AIR_WAIT, file, place) {
        reply["air"] = air;
    }
    let forecast = Forecast::parse(&reply).map_err(http::Error::Unreadable)?;
    Ok(Fresh { reply, forecast, ahead, borrowed: false })
}

/// A place to try a source with: about where the PC is, as far as is known.
fn anywhere() -> Place {
    lock(&CURRENT).as_ref().map_or_else(location::guess, Live::place)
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

    /// For the tests that start a service: only one can be the current one.
    static ALONE: Mutex<()> = Mutex::new(());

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
    fn the_air_quality_may_fail_or_hang() {
        let folder = folder("air");
        let file = folder.join("weather.json");
        let leeds = Place { latitude: 53.8, longitude: -1.55 };
        let oslo = Place { latitude: 59.9, longitude: 10.7 };
        let (old, new) = (serde_json::json!({ "hourly": { "time": [1] } }), serde_json::json!({ "hourly": { "time": [2] } }));
        let wait = Duration::from_millis(50);
        let failing = || Some(beside(|| Err("refused".into())));
        assert_eq!(air_quality(failing(), wait, &file, &leeds), None, "nothing saved yet");
        let saved = serde_json::json!({ "latitude": 53.8, "longitude": -1.55, "forecast": { "air": old } });
        save(&file, &saved.to_string()).unwrap();

        let fresh = new.clone();
        assert_eq!(air_quality(Some(beside(|| Ok(fresh))), Duration::from_secs(5), &file, &leeds), Some(new));
        assert_eq!(air_quality(failing(), wait, &file, &leeds), Some(old.clone()));
        assert_eq!(air_quality(Some(beside(|| Ok(Value::Null))), wait, &file, &leeds), Some(old.clone()));
        assert_eq!(air_quality(failing(), wait, &file, &oslo), None, "another place");
        let start = std::time::Instant::now();
        let hanging = beside(|| {
            std::thread::sleep(Duration::from_secs(2));
            Ok(Value::Null)
        });
        assert_eq!(air_quality(Some(hanging), wait, &file, &leeds), Some(old));
        assert!(start.elapsed() < Duration::from_secs(1));
        std::fs::write(&file, "{ broken").unwrap();
        assert_eq!(air_quality(failing(), wait, &file, &leeds), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_refusal_and_a_change_of_city_leave_nothing_behind() {
        let _alone = lock(&ALONE);
        let folder = folder("refused");
        let file = folder.join("weather.json");
        let leeds = Place { latitude: 53.8, longitude: -1.55 };
        let fetched = || {
            let hour = (clock() / 3600.0).floor() * 3600.0;
            let json = serde_json::json!({ "hourly": { "time": [hour, hour + 3600.0], "weather_code": [3, 3] } });
            let forecast = Forecast::parse(&json).unwrap();
            Outcome { place: Ok(leeds), located: true, rough: false, forecast: Ok(Fresh { reply: json, forecast, ahead: 0.0, borrowed: false }) }
        };
        // Only a service that has asked for a fetch takes one in.
        let begin = |live: &Live| {
            let mut known = lock(&live.known);
            known.refresh();
            assert!(known.due(clock()).is_some());
            known.fetch()
        };
        let live = Live::start_in(&folder, None);
        live.finish(begin(&live), fetched());
        assert_eq!(Live::start_in(&folder, None).place(), leeds, "remembered after a restart");

        let live = Live::start_in(&folder, None);
        live.finish(begin(&live), Outcome { place: Err(NoPlace::Denied), located: false, rough: false, forecast: Err(Trouble::NoAnswer) });
        assert!(!file.exists(), "the refused location is still on disk");
        assert_eq!(Live::start_in(&folder, None).place(), location::guess());

        // A fetch that was under way when a city was picked must not bring the old place back.
        let old = Live::start_in(&folder, None);
        let old_fetch = begin(&old);
        let oslo = Place { latitude: 59.9, longitude: 10.7 };
        let live = Live::start_in(&folder, Some(oslo));
        old.finish(old_fetch, fetched());
        assert_eq!((live.place(), status(), file.exists()), (oslo, Status::default(), false));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_saved_forecast_is_no_trouble() {
        let folder = folder("damaged");
        let file = folder.join("weather.json");
        std::fs::create_dir_all(&folder).unwrap();
        for bad in [&b""[..], b"{", b"\0\0\0\0", b"\xff\xfe", b"[]", b"{\"latitude\":1}"] {
            std::fs::write(&file, bad).unwrap();
            assert!(read(&file).is_none_or(|v| Known::new(None, location::guess(), Some(&v)).place() == location::guess()));
        }
        std::fs::write(&file, vec![b' '; 5 << 20]).unwrap();
        assert!(read(&file).is_none());
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(read(&file).is_none() && save(&file, "new").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A weather service on this PC that answers by the first part of the path.
    #[cfg(windows)]
    fn serve() -> String {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("127.0.0.1:{}", server.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let mut asked = [0u8; 4096];
                let size = stream.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..size]).into_owned();
                let hour = (clock() / 3600.0).floor() * 3600.0;
                let open_meteo = |start: f64| {
                    let time: Vec<f64> = (0..48).map(|h| start + f64::from(h) * 3600.0).collect();
                    serde_json::json!({ "hourly": { "time": time, "weather_code": vec![3; 48], "cloud_cover": vec![100; 48], "pm2_5": vec![5; 48] } })
                };
                let (status, body) = match asked.split(['/', ' ']).nth(2).unwrap_or("") {
                    "good" if asked.contains("&apikey=secret") => ("200 OK", open_meteo(hour).to_string()),
                    "good" => ("401 Unauthorized", "no key".into()),
                    "met" => {
                        assert!(asked.contains("/locationforecast/2.0/complete?lat=") && asked.contains("live-sky-wallpaper"));
                        // Noon today to noon the day after tomorrow, or thereabouts.
                        let day = (hour / 86_400.0) as i64;
                        let entries: Vec<Value> = (-1..3).flat_map(|d| [0, 6, 12, 18].map(|h| (day + d, h))).map(|(d, h)| {
                            let (y, m, d) = date(d);
                            serde_json::json!({ "time": format!("{y}-{m:02}-{d:02}T{h:02}:00:00Z"), "data": {
                                "instant": { "details": { "cloud_area_fraction": 100.0 } },
                                "next_6_hours": { "summary": { "symbol_code": "heavysnow" }, "details": { "precipitation_amount": 12.0 } },
                            }})
                        }).collect();
                        ("200 OK", serde_json::json!({ "properties": { "timeseries": entries } }).to_string())
                    }
                    "old" => ("200 OK", open_meteo(hour - 1e6).to_string()),
                    "page" => ("200 OK", "<html>Welcome</html>".into()),
                    "busy" => ("503 Service Unavailable", "later".into()),
                    _ => ("404 Not Found", "nothing here".into()),
                };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        address
    }

    #[cfg(windows)]
    fn date(day: i64) -> (i64, i64, i64) {
        let all = (2024..2100).flat_map(|y| (1..=12).flat_map(move |m| (1..=31).map(move |d| (y, m, d))));
        all.into_iter().find(|&(y, m, d)| http::days(y, m, d) == day).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn tries_an_address_before_using_it_and_changes_over_smoothly() {
        let _alone = lock(&ALONE);
        let folder = folder("sources");
        let server = serve();
        let good = format!("{server}/good/v1/forecast?apikey=secret");
        for (path, expected) in [
            ("good", "need a key"), ("old", "no forecast this app can read"), ("page", "no forecast this app can read"),
            ("busy", "Try again later"), ("nowhere", "The address may be wrong"),
        ] {
            let told = check(&format!("http://{server}/{path}")).unwrap_err();
            assert!(told.contains(expected), "{path}: {told}");
        }
        assert!(check("127.0.0.1:9").unwrap_err().contains("No answer"));
        assert!(check("nonsense").unwrap_err().contains("look like"));
        assert_eq!(check(""), Ok(Source::Standard));
        let good = check(&good).unwrap();
        let met = check(&format!("{server}/met/locationforecast/2.0/compact")).unwrap();

        let leeds = Some(Place { latitude: 53.8, longitude: -1.55 });
        let live = Live::start_in(&folder, leeds);
        let wait = |until: &dyn Fn(Status) -> bool| {
            for _ in 0..100 {
                live.conditions(clock());
                if until(status()) {
                    return live.conditions(clock());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("{:?}", status());
        };
        live.use_source(&good);
        let cloudy = wait(&|s| s.updated.is_some());
        assert_eq!((cloudy.cloud_low, cloudy.snow, status().problem), (1.0, 0.0, None));
        let updated = status().updated;
        live.use_source(&Source::Other(format!("{server}/busy")));
        assert_eq!(wait(&|s| s.problem == Some(Problem::Offline)), cloudy, "the last good weather stays");
        assert_eq!(status().updated, updated);
        live.use_source(&met);
        assert_eq!(live.conditions(clock()), cloudy, "nothing blinks while the new one is asked");
        assert!(wait(&|s| s.updated != updated).snow > 0.5);
        let saved = std::fs::read_to_string(folder.join("weather.json")).unwrap();
        assert!(!saved.contains("secret"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn windows_goes_before_the_internet_address() {
        let (home, town) = (Place { latitude: 53.801, longitude: -1.551 }, Place { latitude: 53.7, longitude: -1.5 });
        let nobody = || -> Option<Place> { panic!("asked by address") };
        let said = |(place, located, rough): (Result<Place, NoPlace>, bool, bool)| (place.ok(), located, rough);
        let job = |place, rough| Job { locate: true, place, rough, ..Job::default() };
        let silent = || Found::Failed("no answer".into());

        let first = job(None, false);
        assert_eq!(said(locate(&first, |_| Found::At(home), nobody)), (Some(round(home)), true, false));
        // A question on the screen must not keep the sky waiting.
        let asked = |patience| { assert_eq!(patience, FIRST); silent() };
        assert_eq!(said(locate(&first, asked, || Some(town))), (Some(town), true, true));
        assert_eq!(said(locate(&first, |_| Found::Denied, || Some(town))), (Some(town), true, true));
        assert!(matches!(locate(&first, |_| Found::Denied, || None).0, Err(NoPlace::Denied)));
        assert!(matches!(locate(&first, |_| silent(), || None).0, Err(NoPlace::Unknown)));

        // Windows said so before, and only fails to this time.
        let known = job(Some(home), false);
        assert_eq!(said(locate(&known, |_| silent(), nobody)), (Some(home), false, false));
        assert_eq!(said(locate(&known, |_| Found::Denied, || Some(town))), (Some(town), true, true));
        assert!(locate(&known, |_| Found::Denied, || None).0.is_err(), "no longer allowed to know");

        let rough = job(Some(town), true);
        assert_eq!(said(locate(&rough, |_| Found::At(home), nobody)), (Some(round(home)), true, false));
        assert_eq!(said(locate(&rough, |_| Found::Denied, || None)), (Some(town), false, true));

        // A city somebody picked: nobody is asked at all.
        let city = Job { place: Some(home), ..Job::default() };
        assert_eq!(said(locate(&city, |_| panic!("asked Windows"), nobody)), (Some(home), false, false));
    }

    /// Needs the internet and Windows: `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn fetches_for_real_and_starts_from_the_saved_copy() {
        let _alone = lock(&ALONE);
        let folder = folder("live");
        let leeds = Some(Place { latitude: 53.8, longitude: -1.55 });
        let replaced = Live::start_in(&folder, None);
        let live = Live::start_in(&folder, leeds);
        replaced.finish(1, Outcome { place: Ok(replaced.place()), located: true, rough: false, forecast: Err(Trouble::NoAnswer) });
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
        match location::find(LATER, || ()) {
            Found::At(_) => println!("found"),
            Found::Denied => println!("denied"),
            Found::Failed(error) => println!("failed: {error}"),
        }
    }
}
