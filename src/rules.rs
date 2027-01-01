//! Decides when the sky moves and how often it is redrawn. Only the decision: what is going on
//! in Windows comes from pace.rs.
//!
//! It moves only on a clear desktop. With any window open it stands still, and moves only for
//! as long as a change of weather takes.

use std::time::Duration;

use crate::motion::Aim;
use crate::settings::Battery;
use crate::state::Scene;

/// How often a still sky is refreshed, so that it keeps following the time of day.
const STILL: Duration = Duration::from_secs(60);
/// A sky that is drawn less often than this has nothing moving in it.
const EMPTY: Duration = Duration::from_secs(1);
/// A change of weather needs frames at least this often.
const SMOOTH: Duration = Duration::from_micros(33_333);

/// A 60th of a second and a bit, as monitors are not exact.
const CALM: Duration = Duration::from_micros(17_500);

/// How often this scene is drawn when nothing holds it back: with every refresh of the monitor,
/// `refresh` long, as soon as anything moves. Clouds on their own take less than half a pixel for a
/// 60th of a second, so nothing is gained by drawing them more often than that.
pub fn wanted(scene: &Scene, refresh: Duration) -> Duration {
    let least = wanted_at_least(scene);
    let w = &scene.weather;
    let falling = w.rain > 0.0 || w.snow > 0.0 || w.hail > 0.0 || w.sleet > 0.0 || w.thunder > 0.0;
    if least >= EMPTY {
        least
    } else if falling || shooting_star(scene) {
        refresh
    } else {
        refresh * (CALM.as_secs_f32() / refresh.as_secs_f32()).floor().max(1.0) as u32
    }
}

/// How often this scene needs drawing to look right, for when the processor has to do it: whichever
/// of the sky and the weather needs it more often. Whole shares of a 60 Hz screen: 33 ms
/// instead of a 30th of a second would show one frame too briefly every other second.
pub fn wanted_at_least(scene: &Scene) -> Duration {
    let w = &scene.weather;
    let any = |amounts: &[f32]| amounts.iter().any(|&a| a > 0.01);
    let foggy = any(&[w.fog, w.haze, w.smoke, w.dust]);
    // Falling drops need every frame down to the very last one. Banks of fog pass faster than
    // clouds, and cost little in their small texture.
    let weather = if w.rain > 0.0 || w.snow > 0.0 || w.hail > 0.0 || w.thunder > 0.0 || foggy {
        Duration::from_micros(33_333)
    // A closed sky has soft shapes only, and the sun and stars are behind it.
    } else if w.cloud_low > 0.95 {
        Duration::from_millis(100)
    } else if any(&[w.cloud_low, w.cloud_mid, w.cloud_high]) {
        Duration::from_micros(66_667)
    } else {
        Duration::MAX
    };
    weather.min(crate::sky::frame_time(&scene.celestial, w, scene.time))
}

/// Whether a shooting star is crossing the sky, which must not stop half way.
pub fn shooting_star(scene: &Scene) -> bool {
    crate::sky::frame_time(&scene.celestial, &scene.weather, scene.time) < Duration::from_millis(20)
}

/// What the sky is doing, on all monitors alike.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Pace {
    /// Nobody can see it: draw nothing.
    Stopped,
    /// At rest, and moving only while the weather changes. The light still follows the day.
    Still,
    Slow,
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Conditions {
    /// The display is off, locked, showing a screen saver, or another person's session.
    pub away: bool,
    /// At least one window is open on the desktop: see [`Window::is_open`].
    pub open: bool,
    /// Paused from the tray menu.
    pub paused: bool,
    /// Shown over Remote Desktop, where every frame is sent through the network.
    pub remote: bool,
    pub on_battery: bool,
}

impl Conditions {
    /// Whether the sky may move for a change of weather. Otherwise it only fades.
    pub fn plays_changes(&self) -> bool {
        !self.paused && !self.remote
    }
}

impl Pace {
    pub fn choose(now: Conditions, battery: Battery) -> Pace {
        if now.away {
            Pace::Stopped
        } else if now.open || now.paused || now.remote {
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

    pub fn aim(self) -> Aim {
        match self {
            Pace::Stopped => Aim::Freeze,
            Pace::Still => Aim::Rest,
            Pace::Slow | Pace::Full => Aim::Move,
        }
    }

    /// Time between frames, given what the current sky asks for. None means do not draw.
    /// `moving`: it has not come to rest. `changing`: the weather is.
    pub fn interval(self, wanted: Duration, moving: bool, changing: bool) -> Option<Duration> {
        let wanted = if changing { wanted.min(SMOOTH) } else { wanted };
        match self {
            Pace::Stopped => None,
            Pace::Still if moving || changing => Some(wanted),
            Pace::Still => Some(wanted.max(STILL)),
            // Half speed, but not below 10 frames a second, where drifting turns to stepping.
            Pace::Slow => Some(wanted.max((wanted * 2).min(Duration::from_millis(100)))),
            Pace::Full => Some(wanted),
        }
    }
}

/// A window that is visible on some monitor: not minimized, and not on another virtual desktop.
#[derive(Clone, Copy, Debug, Default)]
pub struct Window<'a> {
    pub class: &'a str,
    /// The name of its program's file, in small letters. For a Store app that of the app itself.
    pub program: &'a str,
    pub title: &'a str,
    /// Belongs to the program that shows the taskbar and the desktop.
    pub shell: bool,
    /// Left out of the taskbar.
    pub tool: bool,
    /// Has a title bar, or edges to resize it by.
    pub framed: bool,
    /// Clicks go through it, or never bring it to the front, as with overlays.
    pub overlay: bool,
    pub size: (i32, i32),
}

impl Window<'_> {
    /// Whether the person would say that this window is open. A wrong yes keeps the sky from
    /// ever moving, so what nobody can see or close does not count.
    pub fn is_open(&self) -> bool {
        // Some programs keep a tiny or empty window on the screen.
        if self.overlay || self.tool && !self.framed || self.size.0 < 40 || self.size.1 < 20 {
            return false;
        }
        if self.shell {
            // Folders, file copies and Run, and not the taskbar, its menus and the desktop.
            return matches!(self.class, "CabinetWClass" | "ExploreWClass" | "OperationStatusWindow" | "#32770");
        }
        let part_of_windows = matches!(
            self.class,
            // Start, search and notifications; Alt+Tab and Task View; menus and hints of any
            // program; the desktop's own, if something else shows it.
            "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame"
                | "#32768" | "#32769" | "tooltips_class32" | "SysShadow" | "Xaml_WindowedPopupClass"
                | "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        );
        !part_of_windows && !self.is_sticky_note()
    }

    /// Notes stay on the desktop, so they count as part of it.
    fn is_sticky_note(&self) -> bool {
        matches!(self.program, "microsoft.notes.exe" | "stikynot.exe")
            // The newer one belongs to OneNote, which is an ordinary program otherwise.
            || self.program.starts_with("onenote") && self.title.to_lowercase().contains("sticky notes")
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
    fn moves_only_on_a_clear_desktop() {
        let pace = |now: Conditions| Pace::choose(now, Battery::Slower);
        let clear = Conditions::default();
        let open = Conditions { open: true, ..clear };
        let battery = Conditions { on_battery: true, ..clear };
        assert_eq!(pace(clear), Pace::Full);
        assert_eq!(pace(open), Pace::Still);
        assert_eq!(pace(battery), Pace::Slow);
        assert_eq!(pace(Conditions { open: true, ..battery }), Pace::Still);
        assert_eq!(pace(Conditions { paused: true, ..clear }), Pace::Still);
        assert_eq!(pace(Conditions { remote: true, ..clear }), Pace::Still);
        assert_eq!(pace(Conditions { away: true, ..open }), Pace::Stopped);
        assert_eq!(Pace::choose(battery, Battery::Still), Pace::Still);
        assert_eq!(Pace::choose(battery, Battery::Full), Pace::Full);
        assert!(open.plays_changes() && battery.plays_changes());
        assert!(!Conditions { paused: true, ..open }.plays_changes());
    }

    #[test]
    fn which_windows_are_open() {
        let app = Window { class: "Chrome_WidgetWin_1", program: "chrome.exe", framed: true, size: (800, 600), ..Default::default() };
        assert!(app.is_open());
        assert!(Window { framed: false, ..app }.is_open(), "apps that draw their own frame");
        assert!(Window { tool: true, size: (300, 170), ..app }.is_open(), "a small video on top");
        assert!(!Window { tool: true, framed: false, ..app }.is_open(), "a gadget on the desktop");
        assert!(!Window { overlay: true, ..app }.is_open());
        assert!(!Window { size: (1, 1), ..app }.is_open());

        let shell = Window { shell: true, program: "explorer.exe", ..app };
        for (class, open) in [
            ("CabinetWClass", true), ("#32770", true), ("Shell_TrayWnd", false), ("Progman", false),
            ("WorkerW", false), ("NotifyIconOverflowWindow", false), ("TaskListThumbnailWnd", false),
        ] {
            assert_eq!(Window { class, ..shell }.is_open(), open, "{class}");
        }
        assert!(!Window { class: "Windows.UI.Core.CoreWindow", program: "searchhost.exe", ..app }.is_open());
        assert!(!Window { class: "#32768", framed: false, ..app }.is_open(), "a tray menu");

        let store = Window { class: "ApplicationFrameWindow", ..app };
        assert!(Window { program: "calculatorapp.exe", ..store }.is_open());
        assert!(!Window { program: "microsoft.notes.exe", ..store }.is_open());
        assert!(!Window { program: "stikynot.exe", ..app }.is_open());
        assert!(!Window { program: "onenote.exe", title: "Sticky Notes", ..app }.is_open());
        assert!(Window { program: "onenote.exe", title: "Groceries - OneNote", ..app }.is_open());
        assert!(Window { title: "How to use Sticky Notes - Chrome", ..app }.is_open());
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
            wind: [0.0; 2],
            air: [0.0; 2],
            lightning: 1.0,
            by_clock: 1.0,
            struck: -1.0,
            view: Default::default(),
        };
        scene.celestial.sun_altitude = 40.0;
        let clear = wanted_at_least(&scene);
        scene.weather.cloud_high = 0.4;
        let cloudy = wanted_at_least(&scene);
        scene.weather.fog = 0.8;
        assert!(wanted_at_least(&scene) < cloudy);
        scene.weather = crate::state::Conditions { cloud_low: 1.0, ..Default::default() };
        assert!(wanted_at_least(&scene) > cloudy, "a closed sky");
        scene.weather.snow = 0.2;
        assert!(clear > cloudy && cloudy > wanted_at_least(&scene));
        scene.weather.snow = 0.001;
        assert!(cloudy > wanted_at_least(&scene), "the last flakes must not stutter");
        // With a graphics card, all that matters is whether anything moves.
        let refresh = Duration::from_micros(6944);
        assert_eq!(wanted(&scene, refresh), refresh);
        scene.weather = Default::default();
        assert_eq!(wanted(&scene, refresh), refresh * 2, "the glare of the sun");
        for hz in [30.0, 59.9, 60.0, 75.0] {
            let refresh = Duration::from_secs_f32(1.0 / hz);
            assert_eq!(wanted(&scene, refresh), refresh);
        }
        scene.celestial.scenes = std::array::from_fn(|i| (i == crate::sky::scenes::GOLDEN) as u8 as f32);
        assert!(wanted(&scene, refresh) >= EMPTY, "an empty sky");
    }

    #[test]
    fn intervals() {
        let ms = Duration::from_millis;
        let still = |wanted, moving, changing| Pace::Still.interval(wanted, moving, changing);
        assert_eq!(Pace::Stopped.interval(ms(33), true, true), None);
        assert_eq!(Pace::Slow.interval(ms(33), true, false), Some(ms(66)));
        assert_eq!(Pace::Slow.interval(ms(66), true, false), Some(ms(100)));
        // A calm sky is already slower than that.
        assert_eq!(Pace::Slow.interval(ms(3000), true, false), Some(ms(3000)));
        assert_eq!(still(ms(33), false, false), Some(STILL));
        // It slows down in view, and changing weather must not come in steps.
        assert_eq!(still(ms(33), true, false), Some(ms(33)));
        assert_eq!(still(ms(1000), false, true), Some(SMOOTH));
    }
}
