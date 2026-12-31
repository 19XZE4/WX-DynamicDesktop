//! Decides how often each monitor's sky is redrawn. Only the decision: what is going on
//! in Windows comes from pace.rs.

use std::time::Duration;

use crate::settings::Battery;
use crate::state::Scene;

/// How often a still sky is refreshed, so that it keeps following the time of day.
const STILL: Duration = Duration::from_secs(60);

/// How often this scene needs drawing to look right when nothing holds it back: whichever
/// of the sky and the weather needs it more often. Whole shares of a 60 Hz screen: 33 ms
/// instead of a 30th of a second would show one frame too briefly every other second.
pub fn wanted(scene: &Scene) -> Duration {
    let w = &scene.weather;
    let any = |amounts: &[f32]| amounts.iter().any(|&a| a > 0.01);
    let foggy = any(&[w.fog, w.haze, w.smoke, w.dust]);
    // Broken clouds in a strong wind would jump by more than a pixel at the slower pace.
    let windy = w.wind_speed > 10.0 && w.cloud_low < 0.95 && any(&[w.cloud_low, w.cloud_mid, w.cloud_high]);
    // Falling drops need every frame down to the very last one. Banks of fog pass faster than
    // clouds, and cost little in their small texture.
    let weather = if w.rain > 0.0 || w.snow > 0.0 || w.hail > 0.0 || w.thunder > 0.0 || windy || foggy {
        Duration::from_micros(33_333)
    // A closed sky has soft shapes only, and the sun and stars are behind it.
    } else if w.cloud_low > 0.95 && w.wind_speed < 5.0 {
        Duration::from_millis(100)
    } else if any(&[w.cloud_low, w.cloud_mid, w.cloud_high]) {
        Duration::from_micros(66_667)
    } else {
        Duration::MAX
    };
    weather.min(crate::sky::frame_time(&scene.celestial, w, scene.time))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// Nobody is looking: draw nothing.
    Stopped,
    /// No movement, but the light still follows the day. Also used behind windows, so that
    /// the sky is never hours old at the moment it comes back into view.
    Still,
    Slow,
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Conditions {
    /// Locked, display off, or another person's session is on screen.
    pub away: bool,
    /// A game or other full-screen app is in front, on any monitor.
    pub full_screen: bool,
    /// Paused from the tray menu.
    pub paused: bool,
    /// Shown over Remote Desktop, where every frame is sent through the network.
    pub remote: bool,
    pub on_battery: bool,
}

impl Pace {
    pub fn choose(now: Conditions, covered: bool, battery: Battery) -> Pace {
        if now.away || now.full_screen {
            Pace::Stopped
        } else if covered || now.paused || now.remote {
            Pace::Still
        } else if now.on_battery {
            match battery {
                Battery::Full => Pace::Full,
                Battery::Slower => Pace::Slow,
                Battery::Still => Pace::Still,
            }
        } else {
            Pace::Full
        }
    }

    /// Time between frames, given what the current sky asks for. None means do not draw.
    pub fn interval(self, wanted: Duration) -> Option<Duration> {
        match self {
            Pace::Stopped => None,
            Pace::Still => Some(wanted.max(STILL)),
            // Half speed, but not below 10 frames a second, where drifting turns to stepping.
            Pace::Slow => Some(wanted.max((wanted * 2).min(Duration::from_millis(100)))),
            Pace::Full => Some(wanted),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    fn size(self) -> i64 {
        (self.right - self.left) as i64 * (self.bottom - self.top) as i64
    }

    /// Adds what is left of `self` once `cover` is laid over it: up to four pieces.
    fn cut(self, cover: Area, out: &mut Vec<Area>) {
        let hole = Area {
            left: self.left.max(cover.left),
            top: self.top.max(cover.top),
            right: self.right.min(cover.right),
            bottom: self.bottom.min(cover.bottom),
        };
        if hole.left >= hole.right || hole.top >= hole.bottom {
            out.push(self);
            return;
        }
        let pieces = [
            Area { bottom: hole.top, ..self },
            Area { top: hole.bottom, ..self },
            Area { top: hole.top, bottom: hole.bottom, right: hole.left, ..self },
            Area { top: hole.top, bottom: hole.bottom, left: hole.right, ..self },
        ];
        out.extend(pieces.into_iter().filter(|p| p.left < p.right && p.top < p.bottom));
    }
}

/// Whether the windows together hide the area. Windows snapped side by side can leave
/// slivers between them, so up to 1% may show.
pub fn covered(area: Area, windows: &[Area]) -> bool {
    let limit = area.size() / 100;
    let mut left = vec![area];
    for &window in windows {
        let mut next = Vec::with_capacity(left.len() + 3);
        for piece in left {
            piece.cut(window, &mut next);
        }
        left = next;
        if left.iter().map(|p| p.size()).sum::<i64>() <= limit {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { left: 0, top: 0, right: 1920, bottom: 1040 };

    fn area(left: i32, top: i32, right: i32, bottom: i32) -> Area {
        Area { left, top, right, bottom }
    }

    #[test]
    fn covered_by_one_window_or_several() {
        assert!(!covered(SCREEN, &[]));
        // Maximized windows reach a little past the edges.
        assert!(covered(SCREEN, &[area(-8, -8, 1928, 1048)]));
        assert!(covered(SCREEN, &[area(0, 0, 960, 1040), area(962, 0, 1920, 1040)]));
        assert!(!covered(SCREEN, &[area(0, 0, 960, 1040), area(1000, 0, 1920, 1040)]));
        // Overlaps must not be counted twice.
        assert!(!covered(SCREEN, &[area(0, 0, 1200, 1040), area(100, 0, 1300, 1040)]));
        // A window on the next monitor.
        assert!(!covered(SCREEN, &[area(1920, 0, 3840, 1080)]));
        // A window in the middle leaves a frame around it.
        assert!(!covered(SCREEN, &[area(200, 200, 1700, 900)]));
        // Another window behind it fills that in.
        assert!(covered(SCREEN, &[area(200, 200, 1700, 900), area(-8, -8, 1928, 1048)]));
    }

    #[test]
    fn covered_on_a_monitor_left_of_the_main_one() {
        let left = area(-1080, -400, 0, 1520);
        assert!(covered(left, &[area(-1088, -408, 8, 1528)]));
        assert!(covered(left, &[area(-1080, -400, 0, 560), area(-1080, 560, 0, 1520)]));
        // Maximized on the main monitor, reaching a little way over.
        assert!(!covered(left, &[area(-8, -8, 1928, 1048)]));
    }

    #[test]
    fn unseen_beats_paused_beats_battery() {
        let battery = Conditions { on_battery: true, ..Default::default() };
        let paused = Conditions { paused: true, ..battery };
        assert_eq!(Pace::choose(Conditions::default(), false, Battery::Still), Pace::Full);
        assert_eq!(Pace::choose(battery, false, Battery::Slower), Pace::Slow);
        assert_eq!(Pace::choose(battery, false, Battery::Full), Pace::Full);
        assert_eq!(Pace::choose(battery, false, Battery::Still), Pace::Still);
        assert_eq!(Pace::choose(paused, false, Battery::Full), Pace::Still);
        assert_eq!(Pace::choose(battery, true, Battery::Full), Pace::Still);
        let remote = Conditions { remote: true, ..Default::default() };
        assert_eq!(Pace::choose(remote, false, Battery::Full), Pace::Still);
        assert_eq!(Pace::choose(Conditions { on_battery: true, ..remote }, false, Battery::Full), Pace::Still);
        for unseen in [
            Conditions { away: true, ..battery },
            Conditions { full_screen: true, ..battery },
        ] {
            assert_eq!(Pace::choose(unseen, false, Battery::Full), Pace::Stopped);
        }
    }

    #[test]
    fn busier_skies_get_more_frames() {
        let mut scene = Scene {
            time: 0.0,
            celestial: crate::astro::celestial(0.0, crate::state::Place {
                latitude: 0.0,
                longitude: 0.0,
            }),
            weather: Default::default(),
            drift: [0.0; 2],
            air: [0.0; 2],
            lightning: true,
            view: Default::default(),
            ground: 1.0,
        };
        scene.celestial.sun_altitude = 40.0;
        let clear = wanted(&scene);
        scene.weather.cloud_high = 0.4;
        let cloudy = wanted(&scene);
        scene.weather.fog = 0.8;
        assert!(wanted(&scene) < cloudy);
        scene.weather = crate::state::Conditions { cloud_low: 1.0, wind_speed: 3.0, ..Default::default() };
        assert!(wanted(&scene) > cloudy, "a closed sky in light wind");
        scene.weather.wind_speed = 8.0;
        assert_eq!(cloudy, wanted(&scene));
        scene.weather.snow = 0.2;
        assert!(clear > cloudy && cloudy > wanted(&scene));
        scene.weather.snow = 0.001;
        assert!(cloudy > wanted(&scene), "the last flakes must not stutter");
    }

    #[test]
    fn intervals() {
        let ms = Duration::from_millis;
        assert_eq!(Pace::Stopped.interval(ms(33)), None);
        assert_eq!(Pace::Slow.interval(ms(33)), Some(ms(66)));
        assert_eq!(Pace::Slow.interval(ms(66)), Some(ms(100)));
        // A calm sky is already slower than that.
        assert_eq!(Pace::Slow.interval(ms(3000)), Some(ms(3000)));
        assert_eq!(Pace::Still.interval(ms(33)), Some(STILL));
    }
}
