//! Where the PC is: from Windows if the person allows it, otherwise a rough guess that is
//! only good enough to put the sun in about the right part of the sky.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::state::Place;

pub enum Found {
    At(Place),
    /// The person, or Windows itself, said no.
    Denied,
    Failed(String),
}

/// Windows can take as long as the person does to answer its question, or never answer.
/// So the asking has a thread of its own, and only one at a time.
struct Desk {
    slip: Mutex<Slip>,
    news: Condvar,
}

struct Slip {
    asking: bool,
    waiting: bool,
    answer: Option<(Found, Instant)>,
}

/// An answer that came too late for one fetch is still good for the next.
const KEEPS: Duration = Duration::from_secs(600);

impl Desk {
    const fn new() -> Desk {
        let slip = Slip { asking: false, waiting: false, answer: None };
        Desk { slip: Mutex::new(slip), news: Condvar::new() }
    }

    fn find(
        &'static self,
        patience: Duration,
        ask: impl FnOnce() -> Found + Send + 'static,
        late: impl FnOnce() + Send + 'static,
    ) -> Found {
        let lock = || self.slip.lock().unwrap_or_else(|e| e.into_inner());
        let mut slip = lock();
        slip.answer.take_if(|(_, at)| at.elapsed() > KEEPS);
        if !slip.asking && slip.answer.is_none() {
            let asker = std::thread::Builder::new().name("location".into()).spawn(move || {
                let found = ask();
                let mut slip = lock();
                slip.asking = false;
                slip.answer = Some((found, Instant::now()));
                let missed = !slip.waiting;
                drop(slip);
                self.news.notify_all();
                if missed {
                    late();
                }
            });
            if let Err(error) = asker {
                return Found::Failed(error.to_string());
            }
            slip.asking = true;
        }
        slip.waiting = true;
        let waited = self.news.wait_timeout_while(slip, patience, |s| s.answer.is_none());
        let mut slip = waited.unwrap_or_else(|e| e.into_inner()).0;
        slip.waiting = false;
        match slip.answer.take() {
            Some((found, _)) => found,
            None => Found::Failed("Windows hasn't answered yet".into()),
        }
    }
}

/// Where the PC is, or a failure if Windows takes longer than `patience`. `late` is called
/// when its answer does come: ask again then.
pub fn find(patience: Duration, late: impl FnOnce() + Send + 'static) -> Found {
    static DESK: Desk = Desk::new();
    match DESK.find(patience, ask, late) {
        // Some drivers report the middle of nowhere when they have no idea.
        Found::At(place) if !super::real(place) || (place.latitude == 0.0 && place.longitude == 0.0) => {
            Found::Failed(format!("Windows gave an impossible place: {place:?}"))
        }
        found => found,
    }
}

#[cfg(windows)]
fn ask() -> Found {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};

    let run = || -> windows::core::Result<Found> {
        if Geolocator::RequestAccessAsync()?.join()? == GeolocationAccessStatus::Denied {
            return Ok(Found::Denied);
        }
        // Default accuracy: Wi-Fi or network position, without waking a GPS.
        let span = |seconds| Duration::from_secs(seconds).try_into().unwrap();
        let position = Geolocator::new()?
            .GetGeopositionAsyncWithAgeAndTimeout(span(3600), span(30))?
            .join()?
            .Coordinate()?
            .Point()?
            .Position()?;
        Ok(Found::At(Place { latitude: position.Latitude, longitude: position.Longitude }))
    };
    run().unwrap_or_else(|error| {
        const E_ACCESSDENIED: i32 = 0x80070005u32 as i32;
        if error.code().0 == E_ACCESSDENIED {
            Found::Denied
        } else {
            Found::Failed(error.to_string())
        }
    })
}

#[cfg(not(windows))]
fn ask() -> Found {
    Found::Failed("no location service for this system yet".into())
}

/// Latitude of the country set in Windows, and longitude from the time zone.
#[cfg(windows)]
pub fn guess() -> Place {
    use windows::Win32::Globalization::{GetGeoInfoW, GetUserGeoID, GEOCLASS_NATION, GEO_LATITUDE};
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

    unsafe {
        let mut text = [0u16; 32];
        let len = GetGeoInfoW(GetUserGeoID(GEOCLASS_NATION), GEO_LATITUDE, Some(&mut text), 0);
        let latitude = String::from_utf16_lossy(&text[..(len.max(1) - 1) as usize])
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|l: &f64| l.abs() <= 90.0)
            .unwrap_or(40.0);
        // Bias is minutes behind UTC, and the sun crosses one degree every four minutes.
        let mut zone = TIME_ZONE_INFORMATION::default();
        GetTimeZoneInformation(&mut zone);
        let longitude = (-zone.Bias as f64 / 4.0).clamp(-180.0, 180.0);
        Place { latitude, longitude }
    }
}

#[cfg(not(windows))]
pub fn guess() -> Place {
    Place { latitude: 40.0, longitude: 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const HERE: Place = Place { latitude: 53.8, longitude: -1.55 };

    #[test]
    fn an_unanswered_question_holds_nothing_up() {
        static DESK: Desk = Desk::new();
        let (answer, question) = channel();
        let (told, late) = channel();
        let short = Duration::from_millis(20);
        let ask = move || {
            question.recv().unwrap();
            Found::At(HERE)
        };
        assert!(matches!(DESK.find(short, ask, move || told.send(()).unwrap()), Found::Failed(_)));
        // Asked again meanwhile: no second question on the screen.
        assert!(matches!(DESK.find(short, || panic!("asked twice"), || ()), Found::Failed(_)));
        answer.send(()).unwrap();
        late.recv_timeout(Duration::from_secs(5)).expect("told about the late answer");
        let found = DESK.find(short, || panic!("the answer was there"), || ());
        assert!(matches!(found, Found::At(HERE)));
        // Used up, so the next one asks again.
        let found = DESK.find(Duration::from_secs(5), || Found::Denied, || panic!("not late"));
        assert!(matches!(found, Found::Denied));
    }
}
