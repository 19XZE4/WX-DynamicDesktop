//! What is known right now, what to show for it, and when to fetch again.
//! No threads, network or clock in here, so all of it can be tested.

use serde_json::{json, Value};

use super::forecast::Forecast;
use super::{Problem, Status};
use crate::state::{Conditions, Place};

const REFRESH: f64 = 30.0 * 60.0;
/// A PC rarely moves, and Windows shows an icon each time its location is read.
const RELOCATE: f64 = 3.0 * 3600.0;
/// Within this many degrees of latitude, about 20 km, the forecast at hand still holds.
const NEARBY: f64 = 0.2;

/// What a fetch needs to know before it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// Ask Windows for the location first.
    pub locate: bool,
    /// Where to fetch for, or to fall back on if Windows can't say just now.
    pub place: Option<Place>,
}

/// What a fetch came back with.
pub struct Outcome {
    pub place: Result<Place, NoPlace>,
    /// Windows was asked and answered.
    pub located: bool,
    /// The reply as received, and what it says.
    pub forecast: Option<(Value, Forecast)>,
}

pub enum NoPlace {
    Denied,
    Unknown,
}

pub struct Known {
    /// A city picked by hand; None follows Windows.
    city: Option<Place>,
    guess: Place,
    place: Option<Place>,
    located_at: f64,
    forecast: Option<Forecast>,
    fetched: Option<f64>,
    next: f64,
    failures: u32,
    running: bool,
    problem: Option<Problem>,
}

impl Known {
    pub fn new(city: Option<Place>, guess: Place, saved: Option<&Value>) -> Known {
        let mut known = Known {
            city,
            guess,
            place: city,
            located_at: 0.0,
            forecast: None,
            fetched: None,
            next: 0.0,
            failures: 0,
            running: false,
            problem: None,
        };
        if let Some(saved) = saved {
            known.restore(saved);
        }
        known
    }

    /// Takes the saved forecast back if it is for the place wanted now.
    fn restore(&mut self, saved: &Value) -> Option<()> {
        let place = Place {
            latitude: saved["latitude"].as_f64()?,
            longitude: saved["longitude"].as_f64()?,
        };
        let automatic = saved["automatic"].as_bool()?;
        let fetched = saved["fetched"].as_f64()?;
        let located_at = saved["located"].as_f64()?;
        let forecast = Forecast::parse(&saved["forecast"]).ok()?;
        let wanted = match self.city {
            None => automatic,
            Some(city) => !automatic && city == place,
        };
        if wanted {
            self.place = Some(place);
            self.located_at = located_at;
            self.forecast = Some(forecast);
            self.fetched = Some(fetched);
            self.next = fetched + REFRESH;
        }
        Some(())
    }

    pub fn place(&self) -> Place {
        self.place.unwrap_or(self.guess)
    }

    /// Clear once the forecast has run out, or before there is one.
    pub fn conditions(&self, unix: f64) -> Conditions {
        self.forecast.as_ref().and_then(|f| f.at(unix)).unwrap_or_default()
    }

    pub fn status(&self) -> Status {
        Status { updated: self.fetched, problem: self.problem }
    }

    pub fn refresh(&mut self) {
        self.next = 0.0;
        self.located_at = 0.0;
    }

    /// The next fetch, if one is due and none is running.
    pub fn due(&mut self, unix: f64) -> Option<Job> {
        // A long wait means the clock was set back since it was planned.
        let waiting = unix < self.next && self.next - unix <= REFRESH;
        if self.running || waiting {
            return None;
        }
        if unix - self.next > REFRESH {
            // The PC slept or was paused. Its Wi-Fi may need a minute, not another half hour.
            self.failures = 0;
        }
        self.running = true;
        let fresh = (0.0..RELOCATE).contains(&(unix - self.located_at));
        let locate = self.city.is_none() && (self.place.is_none() || !fresh);
        Some(Job { locate, place: self.place })
    }

    /// Takes in a finished fetch. Returns what to save, if there is something new.
    pub fn finish(&mut self, outcome: Outcome, unix: f64) -> Option<Value> {
        self.running = false;
        let place = match outcome.place {
            Ok(place) => place,
            Err(reason) => {
                self.problem = Some(Problem::LocationOff);
                if matches!(reason, NoPlace::Denied) {
                    // They don't want the app to know, so stop using what it knew.
                    self.forget();
                }
                self.retry(unix);
                return None;
            }
        };
        if outcome.located {
            self.located_at = unix;
        }
        // The same desk can be found a kilometre away from last time. That must not cost the
        // forecast, because the next one may not come through.
        if !self.place.is_some_and(|old| nearby(old, place)) {
            self.forget();
        }
        self.place = Some(place);
        let Some((reply, forecast)) = outcome.forecast else {
            self.problem = Some(Problem::Offline);
            self.retry(unix);
            return None;
        };
        self.problem = None;
        self.failures = 0;
        self.next = unix + REFRESH;
        self.fetched = Some(unix);
        self.forecast = Some(forecast);
        Some(json!({
            "latitude": place.latitude,
            "longitude": place.longitude,
            "automatic": self.city.is_none(),
            "located": self.located_at,
            "fetched": unix,
            "forecast": reply,
        }))
    }

    fn forget(&mut self) {
        self.place = None;
        self.forecast = None;
        self.fetched = None;
    }

    /// 1, 2, 4, 8 and 16 minutes, then every half hour.
    fn retry(&mut self, unix: f64) {
        self.next = unix + (60.0 * f64::from(1u32 << self.failures.min(5))).min(REFRESH);
        self.failures += 1;
    }
}

pub fn nearby(a: Place, b: Place) -> bool {
    // Degrees of longitude shrink towards the poles.
    let east = (a.longitude - b.longitude) * a.latitude.to_radians().cos();
    (a.latitude - b.latitude).hypot(east) < NEARBY
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: f64 = 1_798_700_000.0;
    const GUESS: Place = Place { latitude: 40.0, longitude: 7.0 };
    const LEEDS: Place = Place { latitude: 53.8, longitude: -1.55 };
    const OSLO: Place = Place { latitude: 59.9, longitude: 10.7 };

    fn fetched(place: Place, percent: i32) -> Outcome {
        let start = (T / 3600.0).floor() as i64 * 3600;
        let time: Vec<i64> = (0..168).map(|h| start + h * 3600).collect();
        let reply = json!({ "hourly": {
            "time": time, "weather_code": vec![3; 168], "cloud_cover": vec![percent; 168],
        }});
        let forecast = Forecast::parse(&reply).unwrap();
        Outcome { place: Ok(place), located: true, forecast: Some((reply, forecast)) }
    }

    fn offline() -> Outcome {
        Outcome { place: Ok(LEEDS), located: false, forecast: None }
    }

    #[test]
    fn guesses_then_locates_then_refreshes() {
        let mut known = Known::new(None, GUESS, None);
        assert_eq!((known.place(), known.conditions(T)), (GUESS, Conditions::default()));
        assert_eq!(known.due(T), Some(Job { locate: true, place: None }));
        assert_eq!(known.due(T), None, "one at a time");
        assert!(known.finish(fetched(LEEDS, 100), T).is_some());
        assert_eq!((known.place(), known.conditions(T).cloud_low), (LEEDS, 1.0));
        assert_eq!(known.due(T + 1799.0), None);
        let next = known.due(T + 1800.0);
        assert_eq!(next, Some(Job { locate: false, place: Some(LEEDS) }), "too soon to ask again");
        known.finish(fetched(LEEDS, 0), T + 1800.0);
        assert_eq!(known.conditions(T + 1800.0).cloud_low, 0.0);
    }

    #[test]
    fn survives_a_restart_offline_until_the_forecast_ends() {
        let mut known = Known::new(None, GUESS, None);
        known.due(T);
        let saved = known.finish(fetched(LEEDS, 100), T).unwrap();

        let later = T + 86_400.0;
        let mut known = Known::new(None, GUESS, Some(&saved));
        assert_eq!((known.place(), known.conditions(later).cloud_low), (LEEDS, 1.0));
        assert_eq!(known.due(later), Some(Job { locate: true, place: Some(LEEDS) }));
        assert!(known.finish(offline(), later).is_none());
        assert_eq!(known.status().problem, Some(Problem::Offline));
        assert_eq!(known.conditions(later).cloud_low, 1.0);
        assert_eq!(known.due(later + 59.0), None);
        assert!(known.due(later + 60.0).is_some());
        known.finish(offline(), later + 60.0);
        assert_eq!(known.due(later + 179.0), None, "waits longer each time");
        assert!(known.due(later + 180.0).is_some());
        assert_eq!(known.conditions(T + 8.0 * 86_400.0), Conditions::default());
    }

    #[test]
    fn a_saved_forecast_is_only_for_its_own_place() {
        let mut known = Known::new(Some(LEEDS), GUESS, None);
        assert_eq!(known.due(T), Some(Job { locate: false, place: Some(LEEDS) }));
        let saved = known.finish(fetched(LEEDS, 100), T).unwrap();
        let cloud = |city| Known::new(city, GUESS, Some(&saved)).conditions(T).cloud_low;
        assert_eq!((cloud(Some(LEEDS)), cloud(Some(OSLO)), cloud(None)), (1.0, 0.0, 0.0));
        for broken in [json!(null), json!({ "latitude": 1 }), json!([1, 2])] {
            assert_eq!(Known::new(None, GUESS, Some(&broken)).place(), GUESS);
        }
    }

    #[test]
    fn refused_location_forgets_where_it_was() {
        let mut known = Known::new(None, GUESS, None);
        known.due(T);
        known.finish(fetched(LEEDS, 100), T);
        known.refresh();
        assert_eq!(known.due(T + 60.0), Some(Job { locate: true, place: Some(LEEDS) }));
        let denied = Outcome { place: Err(NoPlace::Denied), located: false, forecast: None };
        known.finish(denied, T + 60.0);
        let status = Status { updated: None, problem: Some(Problem::LocationOff) };
        assert_eq!(known.status(), status);
        assert_eq!((known.place(), known.conditions(T)), (GUESS, Conditions::default()));
    }

    #[test]
    fn keeps_the_forecast_after_a_small_move_offline() {
        for (latitude, cloud) in [(53.81, 1.0), (54.8, 0.0)] {
            let mut known = Known::new(None, GUESS, None);
            known.due(T);
            known.finish(fetched(LEEDS, 100), T);
            let place = Place { latitude, longitude: -1.55 };
            known.finish(Outcome { place: Ok(place), located: true, forecast: None }, T + 11_000.0);
            assert_eq!((known.place(), known.conditions(T + 11_000.0).cloud_low), (place, cloud));
        }
    }

    #[test]
    fn a_clock_set_back_does_not_stop_updates() {
        let mut known = Known::new(Some(LEEDS), GUESS, None);
        known.due(T);
        known.finish(fetched(LEEDS, 10), T);
        assert!(known.due(T - 86_400.0).is_some());
    }

    #[test]
    fn asks_twice_an_hour_at_most_and_soon_after_sleep() {
        let fetches = |online: bool| {
            let mut known = Known::new(Some(LEEDS), GUESS, None);
            let mut count = 0;
            for second in 0..86_400 {
                let now = T + second as f64;
                if known.due(now).is_some() {
                    count += 1;
                    known.finish(if online { fetched(LEEDS, 50) } else { offline() }, now);
                }
            }
            // Asleep for eight hours, and the Wi-Fi takes a moment to come back.
            let wake = T + 86_400.0 + 8.0 * 3600.0;
            assert!(known.due(wake).is_some());
            known.finish(offline(), wake);
            assert!(known.due(wake + 59.0).is_none() && known.due(wake + 60.0).is_some());
            count
        };
        assert_eq!(fetches(true), 48);
        assert!((48..=53).contains(&fetches(false)), "{}", fetches(false));
    }
}
