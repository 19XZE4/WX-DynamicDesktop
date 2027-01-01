//! Ties the pieces together: one hidden window for messages, one loop that draws.
//! Owner: the skeleton.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, Error, Owned, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::compat;
use crate::desktop::{self, Layer};
use crate::live::Live;
use crate::lockscreen::LockScreen;
use crate::{guard, log};
use crate::quality::{self, Drawn, Governor};
use crate::recovery::{self, Recovery};
use crate::render::{Kept, Renderer, Surface};
use crate::settings::{self, Card, Monitors, Settings};
use crate::span::{self, Edges, View};
use crate::state::{self, Blend, Conditions, Follow, Place, Scene};
use crate::ticks::Ticks;
use crate::tray::{self, Command, Tray};
use crate::motion::{self, Aim, Motion};
use crate::rules::{self, Pace};
use crate::usage::{self, Meter};
use crate::{astro, cards, fault, pace, startup, theme, update};

/// Longest wait between turns of the loop, so that paused monitors notice they can go on.
const IDLE: Duration = Duration::from_secs(1);
/// Longer than the wait between two frames of a moving sky.
const TOGETHER: Duration = Duration::from_millis(100);
const CHECK: Duration = Duration::from_secs(2);
/// Docking and undocking change the displays several times in a row. Wait until this long after
/// the last change, but never longer than the second.
const SETTLE: Duration = Duration::from_millis(400);
const SETTLE_MOST: Duration = Duration::from_secs(2);
/// How long the old windows stay under new ones, which take a moment to appear.
const OVERLAP: Duration = Duration::from_millis(250);
const MISSING: Duration = Duration::from_secs(15);
/// How long to wait for a monitor to ask for its next frame before drawing it anyway.
const UNASKED: Duration = Duration::from_millis(100);
/// A fade needs frames at least this often.
const SMOOTH: Duration = Duration::from_micros(33_333);
/// How often the log says what the app is using: soon after starting, then now and then.
const FIRST_USAGE: Duration = Duration::from_secs(60);
const USAGE: Duration = Duration::from_secs(600);
/// After drawing for this long, the graphics are not going to take the app down.
const PROVEN: Duration = Duration::from_secs(60);
/// A frame this much later than twice the plan is late.
const LATE: Duration = Duration::from_millis(10);
/// When a frame was not taken, the next try.
const BUSY: Duration = Duration::from_millis(8);
/// Once the sky has stood still for this long, it gives back the memory that only movement needs.
const SETTLED: Duration = Duration::from_secs(30);
const MENU_TIMER: usize = 1;
/// To the control window, from a second copy.
const OPENED_AGAIN: u32 = WM_APP + 2;
/// Set on the control window once it answers no more, which can be seconds before the end.
const CLOSING: PCWSTR = w!("WXClosing");
/// From shellapi.h.
const NIN_KEYSELECT: u32 = WM_USER + 1;

thread_local! {
    static WALLPAPER: RefCell<Wallpaper> = RefCell::new(Wallpaper::new());
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    // Plain cells, because the window procedure can run in the middle of a tick.
    /// When the displays began to change, and when they last did.
    static CHANGING: Cell<Option<(Instant, Instant)>> = const { Cell::new(None) };
    static CHECK_NOW: Cell<bool> = const { Cell::new(false) };
    static RELOAD: Cell<bool> = const { Cell::new(false) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

struct Attached {
    layer: Layer,
    /// All there were, also any that could not be drawn on.
    monitors: Vec<RECT>,
    windows: Vec<HWND>,
    screens: Vec<Screen>,
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.screens.clear();
        for hwnd in self.windows.drain(..) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

struct Screen {
    window: HWND,
    monitor: RECT,
    view: View,
    surface: Surface,
    /// What is on it now, and since when.
    shown: (Scene, Instant),
    /// When it was last this monitor's turn.
    turn: Instant,
    /// The picture it stood still on, and for how many seconds that has been fading out.
    leaving: Option<(Kept, f32)>,
    /// Nothing was drawn on it since, because nobody could see it.
    slept: bool,
    /// How long the last frame was meant to stay up.
    wait: Duration,
    next_frame: Instant,
    /// How long one picture of the monitor lasts.
    refresh: Duration,
    /// The next frame is due as soon as the monitor asks for it.
    asking: bool,
    /// How often it asks, and for how many times the last frame was meant to stay.
    ticks: Ticks,
    stays: u32,
}

struct Wallpaper {
    settings: Settings,
    live: Live,
    lock_screen: LockScreen,
    blend: Blend,
    /// The weather in the last frame.
    shown: Conditions,
    renderer: Option<Renderer>,
    /// Which card it was asked to draw on.
    card: Card,
    /// What to do about failures of it.
    recovery: Recovery,
    /// Set while the mark is up that says this start may yet be brought down.
    unproven: Option<Instant>,
    /// The sharpest picture there was memory for.
    sharpest: usize,
    attached: Option<Attached>,
    /// The windows before these, until the new ones have appeared.
    leaving: Option<(Attached, Instant)>,
    /// When to try again to draw on a monitor that failed while others worked.
    try_missing: Instant,
    was_away: bool,
    /// What the sky is doing, on all monitors alike.
    pace: Pace,
    motion: Motion,
    /// The weather may have changed while nothing was drawn.
    catch_up: bool,
    /// Animation seconds. Only runs while the sky moves.
    time: f64,
    last_scene: Instant,
    frames: u64,
    /// How many of them came much later than planned.
    late: u64,
    meter: Meter,
    /// Watches over the drawing time. Comes and goes with the renderer.
    governor: Option<Governor>,
    /// When it last looked, and the drawing time and frames up to then.
    judged: (Instant, (Duration, u32), u64),
    next_usage: Instant,
    /// Windows were not where they belong when last checked.
    misplaced: bool,
    /// Since when the sky has stood still, if it does.
    quiet: Option<Instant>,
    /// The renderer has given its working memory back.
    resting: bool,
    testing: bool,
    next_check: Instant,
    last_error: String,
}

impl Wallpaper {
    fn new() -> Wallpaper {
        let now = Instant::now();
        let settings = Settings::load();
        Wallpaper {
            live: Live::start(&settings),
            lock_screen: LockScreen::new(settings.lock_screen),
            settings,
            blend: Blend::default(),
            shown: Conditions::default(),
            renderer: None,
            card: Card::Automatic,
            recovery: Recovery::default(),
            unproven: None,
            sharpest: 0,
            attached: None,
            leaving: None,
            try_missing: now,
            was_away: false,
            pace: Pace::Full,
            motion: Motion::default(),
            catch_up: false,
            time: 0.0,
            last_scene: now,
            frames: 0,
            late: 0,
            meter: Meter::new(None, 0),
            governor: None,
            judged: (now, (Duration::ZERO, 0), 0),
            next_usage: now + FIRST_USAGE,
            misplaced: false,
            quiet: None,
            resting: false,
            testing: std::env::var_os("WXDD_TEST").is_some(),
            next_check: now,
            last_error: String::new(),
        }
    }

    /// Draws what is due and does whatever upkeep is due. Returns how long the loop may
    /// sleep. Never fails: problems are logged and retried.
    fn tick(&mut self) -> Duration {
        let now = Instant::now();
        if RELOAD.take() {
            let old = std::mem::replace(&mut self.settings, Settings::load());
            if old.location != self.settings.location {
                self.live = Live::start(&self.settings);
            } else if old.source != self.settings.source {
                self.live.use_source(&self.settings.source);
            }
            // Shown at once, by the frame that a change of settings asks for.
            self.arrange();
        }
        if self.leaving.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.leaving = None;
        }
        // Back from the lock screen, sleep or Remote Desktop: do not wait for the next check.
        let away = pace::away();
        let back = std::mem::replace(&mut self.was_away, away) && !away;
        let mut rebuild = false;
        if let Some((first, last)) = CHANGING.get() {
            rebuild = now >= last + SETTLE || now >= first + SETTLE_MOST;
            if rebuild {
                CHANGING.set(None);
            }
        }
        let hurry = CHECK_NOW.take() || back;
        if hurry {
            self.recovery.hurry();
        }
        if hurry || rebuild {
            self.try_missing = now;
            self.next_check = now;
        }
        let checking = now >= self.next_check;
        if checking {
            self.next_check = now + CHECK;
            if self.unproven.is_some_and(|since| now.duration_since(since) > PROVEN) {
                self.proven();
            }
            if self.recovery.software_over(now) {
                log::write("trying the graphics card again");
                self.detach();
                self.renderer = None;
            }
            self.update(now);
            if self.attached.is_none() && update::installing() {
                // The new version brings the sky. Showing it here first would make it blink.
                return IDLE;
            }
            if rebuild || !self.healthy() {
                if !self.recovery.ready(now) {
                    // The person's own wallpaper shows meanwhile.
                    self.detach();
                } else if let Err(error) = self.attach() {
                    self.detach();
                    if error != self.last_error {
                        log::write(&format!("not attached, will keep trying: {error}"));
                        self.last_error = error;
                    }
                }
            }
        }
        if checking {
            settings::catch_up();
            if Settings::load() != self.settings {
                RELOAD.set(true);
            }
        }
        // Asked afresh, because the setting also turns itself off.
        if checking && self.lock_screen.due(Settings::load().lock_screen) && !pace::do_not_disturb() {
            self.renew_lock_screen(now);
        }
        match self.renderer.as_ref().map(Renderer::take_image) {
            Some(Ok(Some((size, bgra)))) => self.lock_screen.show(size, bgra),
            Some(Err(error)) => self.lock_screen_failed(&error),
            _ => {}
        }
        self.keep_to_budget(now);
        if now >= self.next_usage {
            self.next_usage = now + USAGE;
            let over = self.meter.running().as_secs();
            let usage = self.meter.read(self.renderer.as_ref(), self.frames);
            let c = &self.shown;
            log::write(&format!(
                "used over {over} s: {usage}; {} frames late so far; now cloud {:.1}/{:.1}/{:.1} fog {:.1} rain {:.1} snow {:.1}",
                self.late, c.cloud_low, c.cloud_mid, c.cloud_high, c.fog, c.rain, c.snow
            ));
        }
        match self.draw() {
            Ok(wait) => match CHANGING.get() {
                Some(_) => wait.min(SETTLE / 4),
                None => wait,
            },
            Err(error) => {
                self.graphics_failed("drawing", &error);
                IDLE
            }
        }
    }

    /// Installs a new version when nobody would see the sky go away for a moment, or when the
    /// person asked for it. The installer closes this copy and starts the new one.
    fn update(&mut self, now: Instant) {
        let hidden = self.attached.as_ref().is_some_and(|a| a.screens.iter().all(|s| pace::covered(s.monitor)));
        let moment = update::Moment {
            on: self.settings.updates,
            starting: self.frames == 0,
            unseen: pace::away() || hidden && !pace::do_not_disturb(),
            // A pause is not remembered over a restart, and a window would be closed.
            engaged: MENU_OPEN.get() || pace::paused() || update::window_open(),
        };
        if let Some(news) = update::turn(now, moment) {
            TRAY.with(|t| {
                if let Some(tray) = t.try_borrow().ok().as_ref().and_then(|t| t.as_ref()) {
                    tray.say(&news);
                }
            });
        }
    }

    /// Lets go of everything that was drawn with, and plans the next try.
    fn graphics_failed(&mut self, doing: &str, error: &Error) {
        let reason = self.renderer.as_ref().and_then(|r| r.lost());
        let reason = reason.map_or(String::new(), |r| format!(" (graphics lost: {r})"));
        self.detach();
        let step = self.renderer.take().map_or(0, |r| r.quality_step());
        if error.code() == E_OUTOFMEMORY && step + 1 < quality::STEPS.len() {
            self.sharpest = step + 1;
        }
        let now = Instant::now();
        let before = self.recovery.software(now);
        let wait = self.recovery.failed(now);
        log::write(&format!("{doing} failed, next try in {} s: {error}{reason}", wait.as_secs()));
        if self.recovery.software(now) && !before {
            log::write("too many failures, drawing without the graphics card for an hour");
        }
    }

    /// The graphics work, or the app is closing in good order. Either way the next start has
    /// nothing to fear.
    fn proven(&mut self) {
        if self.unproven.take().is_some() {
            let _ = std::fs::remove_file(starting_file());
        }
    }

    /// The first time in this run, asks whether the graphics brought down the last ones.
    fn mark_start(&mut self) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let (avoid, left) = recovery::starting(std::fs::read_to_string(starting_file()).ok().as_deref());
            if avoid || guard::avoid_graphics_card() {
                log::write("the last starts did not survive, so this one does without the graphics card");
                self.recovery.distrust(Instant::now());
            }
            if std::fs::write(starting_file(), left).is_ok() {
                self.unproven = Some(Instant::now());
            }
        });
    }

    /// Draws the main monitor's sky once more, for the lock screen.
    fn renew_lock_screen(&mut self, now: Instant) {
        let Some(monitor) = desktop::monitors().into_iter().find(|m| m.left == 0 && m.top == 0) else { return };
        if self.renderer.as_ref().is_none_or(Renderer::image_coming) {
            return;
        }
        let scene = self.scene(now);
        // Nothing else to share the sky with, and no flash that stays. The weather as it is now,
        // while the wallpaper behind the lock screen waits with a change until it can be seen.
        let weather = if self.testing { scene.weather } else { self.live.conditions(unix_time()).drawable() };
        let scene = Scene { lightning: 0.0, view: View::default(), weather, ..scene };
        let size = ((monitor.right - monitor.left) as u32, (monitor.bottom - monitor.top) as u32);
        let renderer = self.renderer.as_ref().unwrap();
        // No sharper than the wallpaper, which slow graphics may have had to make softer.
        if let Err(error) = renderer.start_image(renderer.quality().picture_size(size), &scene) {
            self.lock_screen_failed(&error);
        }
        self.resting = false;
    }

    /// The graphics may be gone. While the PC is locked nothing else would notice that.
    fn lock_screen_failed(&mut self, error: &Error) {
        self.lock_screen.postpone(&error.to_string());
        if self.renderer.as_ref().is_some_and(|r| r.lost().is_some()) {
            self.graphics_failed("drawing the lock screen", error);
        }
    }

    /// Whether the windows are still there, in order and in the right places, and drawn by
    /// graphics that are still current.
    fn healthy(&mut self) -> bool {
        let Some(attached) = &self.attached else { return false };
        if !attached.layer.keep_in_place(&attached.windows) {
            return false;
        }
        if !self.renderer.as_ref().is_some_and(Renderer::is_current) {
            log::write("graphics changed");
            self.recovery.changed(Instant::now());
            return false;
        }
        if self.card != self.settings.card.now(pace::on_battery()) && cards::several() {
            log::write("changing to the other graphics card");
            return false;
        }
        let renderer = self.renderer.as_ref().unwrap();
        if !attached.screens.iter().all(|s| renderer.still_fits(&s.surface, s.window)) {
            log::write("a screen takes other colours now");
            return false;
        }
        if attached.monitors != desktop::monitors() {
            log::write("windows no longer fit the monitors");
            return false;
        }
        if attached.screens.len() < attached.monitors.len() && Instant::now() >= self.try_missing {
            log::write("trying the missing monitor again");
            return false;
        }
        // Explorer can move its own window, and ours with it, after the displays change.
        let mut misplaced = false;
        for screen in &attached.screens {
            if desktop::place_of(screen.window) != Some(screen.monitor) {
                misplaced = true;
                attached.layer.move_back(screen.window, screen.monitor);
            }
        }
        if misplaced && !self.misplaced {
            log::write("windows were moved, putting them back");
        }
        self.misplaced = misplaced;
        true
    }

    /// Makes the picture softer when drawing it takes too much of the graphics card's time.
    fn keep_to_budget(&mut self, now: Instant) {
        let total = self.time_drawing();
        let (Some(renderer), Some(governor)) = (&self.renderer, &mut self.governor) else { return };
        let (since, (busy, frames), late) = self.judged;
        let passed = now.duration_since(since);
        if passed < Governor::EVERY {
            return;
        }
        self.judged = (now, total, self.late);
        let drawn = Drawn {
            busy: total.0.saturating_sub(busy),
            frames: total.1.saturating_sub(frames),
            late: (self.late - late) as u32,
        };
        if governor.judge(drawn, passed) {
            let step = governor.step();
            renderer.set_quality(step);
            log::write(&format!("quality step {step}: {:?}, frames {} times as long", renderer.quality(), governor.slower()));
            if let Err(error) = std::fs::write(quality_file(), quality::to_remember(step, &renderer.adapter)) {
                log::write(&format!("quality not saved: {error}"));
            }
        }
    }

    /// How long drawing has taken so far, and for how many frames. Without a graphics card to
    /// ask, drawing is as good as all that the processor does here.
    fn time_drawing(&self) -> (Duration, u32) {
        match &self.renderer {
            Some(renderer) if renderer.is_timed() => renderer.time_drawing(),
            _ => {
                let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
                (usage::processor_time() / cores, self.frames as u32)
            }
        }
    }

    /// Moves everything on to `now` and returns the sky, still without a monitor's view of it.
    fn scene(&mut self, now: Instant) -> Scene {
        let passed = now.saturating_duration_since(self.last_scene);
        self.last_scene = now;
        let screens = self.attached.iter().flat_map(|a| &a.screens);
        let planned = screens.filter(|s| !s.slept).map(|s| s.wait).min().unwrap_or_default();
        let counted = motion::counted(passed, planned);
        let moving = self.motion.advance(counted);
        self.time = (self.time + moving as f64) % 3600.0;
        if self.testing {
            // Noon at the fallback place under a clear sky, so CI knows what to look for.
            let place = Place { latitude: 40.0, longitude: 0.0 };
            return Scene {
                time: self.time as f32,
                celestial: astro::celestial(1_782_043_200.0, place),
                weather: Conditions::default(),
                drift: [0.0; 2],
                wind: [0.0; 2],
                air: [0.0; 2],
                lightning: 0.0,
                by_clock: 1.0,
                struck: -1.0,
                view: View::default(),
            };
        }
        let unix = unix_time();
        let celestial = astro::celestial(unix, self.live.place());
        let how = match self.pace {
            Pace::Stopped => Follow::Hold,
            Pace::Still if pace::do_not_disturb() => Follow::Briefly,
            Pace::Still => Follow::Change,
            _ if self.catch_up => Follow::Change,
            _ => Follow::Slowly,
        };
        self.catch_up = how == Follow::Hold;
        let weather = self.blend.step(self.live.conditions(unix), how, counted, moving);
        self.shown = weather;
        let (by_clock, struck) = self.blend.strikes();
        Scene {
            time: self.time as f32,
            celestial,
            weather,
            drift: self.blend.drift.map(|d| d as f32),
            wind: state::WIND,
            air: self.blend.air,
            lightning: self.settings.lightning as u32 as f32,
            by_clock,
            struck,
            view: View::default(), // set for each monitor when it is drawn
        }
    }

    /// Makes windows for the monitors there are now. Any old ones are left under them for a
    /// moment, so that the plain wallpaper never shows in between.
    fn attach(&mut self) -> std::result::Result<(), String> {
        let layer = Layer::find()?;
        // After a driver update this may be the software stand-in, or a device that is gone.
        let card = self.settings.card.now(pace::on_battery());
        let other = self.card != card && cards::several();
        if self.renderer.as_ref().is_some_and(|r| !r.is_current() || other) {
            self.renderer = None;
        }
        if self.renderer.is_none() {
            self.mark_start();
            let software = self.recovery.software(Instant::now());
            if !software {
                let _ = fault::check("crash").and(fault::check("trap"));
            }
            let renderer = match if software { Renderer::software() } else { Renderer::new(card) } {
                Ok(renderer) => renderer,
                Err(error) => {
                    self.graphics_failed("Direct3D", &error);
                    return Err(format!("Direct3D: {error}"));
                }
            };
            let start = std::fs::read_to_string(quality_file()).unwrap_or_default();
            let step = quality::remembered(&start, &renderer.adapter);
            // Software drawing starts light and works its way up.
            let step = match (renderer.in_software, renderer.integrated) {
                (true, _) => quality::STEPS.len() - 1,
                (_, true) => step,
                _ => 0,
            };
            let governor = Governor::new(renderer.integrated, step, self.sharpest);
            let step = governor.step();
            renderer.set_quality(step);
            self.governor = Some(governor);
            let kind = match (renderer.in_software, renderer.integrated) {
                (true, _) => "software",
                (_, true) => "integrated",
                _ => "own memory",
            };
            log::write(&format!("graphics: {} ({kind}), quality step {step}", renderer.adapter));
            self.renderer = Some(renderer);
            self.card = card;
            self.judged = (Instant::now(), self.time_drawing(), self.late);
        }
        let scene = self.scene(Instant::now());
        let renderer = self.renderer.as_ref().unwrap();

        let monitors = desktop::monitors();
        let mut attached =
            Attached { layer, monitors: monitors.clone(), windows: Vec::new(), screens: Vec::new() };
        let places = layout(&monitors, self.settings.monitors);
        let mut failure = None;
        for (rect, view) in monitors.into_iter().zip(places) {
            let size = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
            let what = format!("monitor {}x{} at {},{}", size.0, size.1, rect.left, rect.top);
            let part = self.part(&scene, view);
            let mut open = || -> Result<Screen> {
                let window = layer.create_window(rect)?;
                attached.windows.push(window);
                let surface = renderer.surface(window, size)?;
                // Draw before showing, so there is never an empty flash.
                renderer.draw(&surface, &part, None, 1)?;
                unsafe {
                    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                }
                let now = Instant::now();
                let refresh = Duration::from_secs_f32(1.0 / cards::refresh_rate(window));
                Ok(Screen {
                    window, monitor: rect, view, surface,
                    shown: (part, now), turn: now, leaving: None, slept: false, wait: Duration::ZERO, next_frame: now, refresh, asking: false,
                    ticks: Ticks::new(refresh), stays: 1,
                })
            };
            match open() {
                Ok(screen) => {
                    log::write(&format!("{what}, {:.0} Hz{}", 1.0 / screen.refresh.as_secs_f32(), screen.surface.depth()));
                    attached.screens.push(screen);
                }
                // The others can do without it.
                Err(error) => {
                    log::write(&format!("no window or surface on {what}: {error}"));
                    failure = Some(error);
                }
            }
        }
        if let Some(error) = failure {
            // A softer picture on every monitor is better than none on some.
            let softer = error.code() == E_OUTOFMEMORY && renderer.quality_step() + 1 < quality::STEPS.len();
            if attached.screens.is_empty() || softer {
                // Explorer may just have gone. Otherwise the device itself may be lost, so the
                // next try starts with a new one.
                if layer.is_there() {
                    self.graphics_failed("window or surface", &error);
                }
                return Err(format!("window or surface: {error}"));
            }
            self.try_missing = Instant::now() + MISSING;
        }
        if let Some(old) = self.attached.replace(attached) {
            self.leaving = Some((old, Instant::now() + OVERLAP));
        }
        log::write(&format!("attached: {layer:?}"));
        self.last_error.clear();
        self.resting = false;
        Ok(())
    }

    /// Gives each monitor its part of the sky.
    fn arrange(&mut self) {
        let Some(attached) = &mut self.attached else { return };
        let monitors: Vec<RECT> = attached.screens.iter().map(|s| s.monitor).collect();
        for (screen, view) in attached.screens.iter_mut().zip(layout(&monitors, self.settings.monitors)) {
            screen.view = view;
        }
    }

    /// The sky as one monitor shows it.
    fn part(&self, scene: &Scene, view: View) -> Scene {
        Scene { view, lightning: scene.lightning * self.motion.speed(), ..*scene }
    }

    fn draw(&mut self) -> Result<Duration> {
        let now = Instant::now();
        for screen in self.attached.iter_mut().flat_map(|a| &mut a.screens).filter(|s| s.asking) {
            if screen.surface.asked() {
                (screen.asking, screen.next_frame) = (false, now);
            }
        }
        let due = |s: &Screen| s.next_frame <= now;
        // A sky at rest is drawn once a minute, which would be long to wait for new weather.
        let outdated = self.pace == Pace::Still && !self.testing && self.blend.outdated(self.live.conditions(unix_time()));
        if pace::changed() | outdated {
            for screen in self.attached.iter_mut().flat_map(|a| &mut a.screens) {
                screen.next_frame = now;
            }
        }
        let (Some(attached), Some(_)) = (&self.attached, &self.renderer) else { return Ok(IDLE) };
        if attached.screens.iter().any(due) {
            // In one sky the monitors move together, or things would jump between them.
            let soon = if self.settings.monitors == Monitors::Span { now + TOGETHER } else { now };
            self.pace = pace::now(&self.settings);
            let scene = self.scene(now);
            let slower = self.governor.as_ref().map_or(1, |g| g.slower());
            let plays = self.blend.playing() && pace::plays_changes();
            self.motion.aim(match self.pace.aim() {
                // A shooting star must not stop half way.
                Aim::Rest if self.pace == Pace::Still && plays || rules::shooting_star(&scene) => Aim::Move,
                aim => aim,
            });
            let (moving, changing) = (self.motion.moving(), self.blend.changing());
            let (pace, resting) = (self.pace, !moving && !changing);
            // Taken out for the loop, which needs the rest of `self` as well.
            let Some(mut attached) = self.attached.take() else { return Ok(IDLE) };
            let mut result = Ok(());
            for screen in attached.screens.iter_mut().filter(|s| s.next_frame <= if s.asking { now } else { soon }) {
                screen.asking = false;
                // The light of a resting sky can wait until the windows in front are gone.
                if pace == Pace::Stopped || resting && pace::covered(screen.monitor) {
                    screen.slept = true;
                    screen.next_frame = now + IDLE;
                    continue;
                }
                let renderer = self.renderer.as_ref().unwrap();
                let (shown, since) = &screen.shown;
                let stood = now.duration_since(*since);
                let passed = now.duration_since(std::mem::replace(&mut screen.turn, now));
                let late = !screen.slept && stood > screen.wait * 2 + LATE;
                if screen.slept && motion::stale(stood) {
                    let over = screen.leaving.as_ref().map(|(kept, seconds)| (kept, motion::left(*seconds)));
                    match renderer.keep(&screen.surface, shown, over) {
                        Ok(kept) => screen.leaving = Some((kept, 0.0)),
                        // Then the new picture comes at once.
                        Err(error) if renderer.lost().is_none() => {
                            log::write(&format!("no memory to fade: {error}"));
                            screen.leaving = None;
                        }
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                } else if let Some((_, seconds)) = &mut screen.leaving {
                    *seconds += motion::counted(passed, screen.wait);
                }
                screen.slept = false;
                screen.leaving.take_if(|(_, seconds)| motion::left(*seconds) <= 0.0);
                let part = self.part(&scene, screen.view);
                let renderer = self.renderer.as_ref().unwrap();
                let wanted = if renderer.in_software {
                    rules::wanted_at_least(&part)
                } else {
                    rules::wanted(&part, screen.refresh * renderer.quality().refreshes)
                };
                let Some(wait) = pace.interval(wanted, moving, changing) else {
                    screen.next_frame = now + IDLE;
                    continue;
                };
                // Never fewer than one a second: that would look stuck.
                screen.wait = (wait * slower).min(IDLE).max(wait);
                if screen.leaving.is_some() {
                    screen.wait = screen.wait.min(SMOOTH);
                }
                let over = screen.leaving.as_ref().map(|(kept, seconds)| (kept, motion::left(*seconds)));
                // A whole number of the monitor's own pictures, which keeps the movement even.
                let refreshes = (screen.wait.as_secs_f32() / screen.refresh.as_secs_f32()).round() as u32;
                let paced = refreshes <= 4 && screen.surface.ready().is_some();
                let stays = if paced { screen.ticks.in_time(screen.wait) } else { 1 };
                match renderer.draw(&screen.surface, &part, over, stays) {
                    Ok(false) => {
                        screen.next_frame = now + BUSY;
                        continue;
                    }
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                    Ok(true) => {
                        self.frames += 1;
                        self.late += late as u64;
                        screen.shown = (part, now);
                    }
                }
                // Counted from when it was due, so small delays do not add up.
                screen.next_frame = (screen.next_frame + screen.wait).max(now);
                if paced {
                    screen.ticks.handed(now, std::mem::replace(&mut screen.stays, stays));
                    (screen.asking, screen.next_frame) = (true, now + screen.wait + UNASKED);
                }
                self.resting = false;
            }
            // A game may have better use for the memory.
            let unseen = (pace == Pace::Stopped || pace::do_not_disturb()) && attached.screens.iter().all(|s| s.slept);
            let quiet = resting && attached.screens.iter().all(|s| s.leaving.is_none());
            self.quiet = quiet.then(|| self.quiet.unwrap_or(now));
            self.attached = Some(attached);
            result?;
            if unseen && !self.resting {
                let surfaces = self.attached.iter().flat_map(|a| &a.screens).map(|s| &s.surface);
                self.renderer.as_ref().unwrap().let_go(surfaces);
                self.renderer.as_ref().unwrap().rest();
                self.resting = true;
            }
        }
        self.let_go(now);
        let next = self.attached.iter().flat_map(|a| &a.screens).map(|s| s.next_frame).min();
        let now = Instant::now();
        Ok(next.map_or(IDLE, |n| n.saturating_duration_since(now)).min(IDLE))
    }

    /// Gives back what only a moving sky needs, once it has stood still for a while.
    fn let_go(&self, now: Instant) {
        if self.quiet.is_some_and(|since| now.duration_since(since) >= SETTLED) {
            if let (Some(renderer), Some(attached)) = (&self.renderer, &self.attached) {
                renderer.let_go(attached.screens.iter().map(|s| &s.surface));
            }
        }
    }

    /// What tells that a monitor wants its next frame.
    fn waiting_for(&self) -> Vec<HANDLE> {
        let screens = self.attached.iter().flat_map(|a| &a.screens);
        screens.filter(|s| s.asking).filter_map(|s| s.surface.ready()).collect()
    }

    fn detach(&mut self) {
        self.leaving = None;
        if let Some(attached) = self.attached.take() {
            let layer = attached.layer;
            drop(attached);
            layer.repaint();
        }
    }
}

/// The view of each monitor.
fn layout(monitors: &[RECT], how: Monitors) -> Vec<View> {
    let edges: Vec<Edges> = monitors.iter().map(|m| [m.left, m.top, m.right, m.bottom]).collect();
    match how {
        Monitors::Span => span::across(&edges),
        Monitors::Each => span::each(&edges),
    }
}

pub fn quality_file() -> std::path::PathBuf {
    log::path().with_file_name("quality.txt")
}

fn unix_time() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn starting_file() -> std::path::PathBuf {
    log::path().with_file_name("starting.txt")
}

fn tick() -> Duration {
    guard::beat();
    WALLPAPER.with(|w| w.try_borrow_mut().map_or(IDLE, |mut w| w.tick()))
}

/// A second copy would fight the first over the desktop. Opening the app again shows the
/// menu of the one that runs, or waits for one that is just closing. `takes_over`: that one has
/// crashed or hangs, and will be gone in a moment.
fn only_copy(takes_over: bool) -> Option<Owned<HANDLE>> {
    unsafe {
        // An error means that it is there but out of reach: the first was run as administrator.
        let made = CreateMutexW(None, true, w!("Local\\WX-DynamicDesktop"));
        let first = GetLastError() != ERROR_ALREADY_EXISTS;
        let mutex = made.ok().map(|m| Owned::new(m));
        if first && mutex.is_some() {
            return mutex;
        }
        let running = FindWindowW(w!("WXDynamicDesktop"), None).ok();
        if let Some(running) = running.filter(|&r| !takes_over && GetPropW(r, CLOSING).is_invalid()) {
            let mut process = 0;
            GetWindowThreadProcessId(running, Some(&mut process));
            // Otherwise its menu would not close when you click elsewhere.
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(running), OPENED_AGAIN, WPARAM(0), LPARAM(0));
            return None;
        }
        let mutex = mutex?;
        let free = WaitForSingleObject(*mutex, 20_000);
        (free == WAIT_OBJECT_0 || free == WAIT_ABANDONED).then_some(mutex)
    }
}

pub fn run(args: &[String]) {
    // Held until the app ends. None: another copy is running.
    let Some(_only) = only_copy(guard::takes_over(args)) else { return };
    log::init(log::MAIN);
    if guard::given_up() {
        log::write("staying closed until the next start, because starting again did not help");
        guard::leaving();
        // The last picture may still be on the desktop.
        if let Ok(layer) = Layer::find() {
            layer.repaint();
        }
        guard::end();
    }
    guard::start();
    guard::before_trying_again();
    if guard::avoid_graphics_card() {
        log::write("started again without the graphics card");
    }
    log::write(&format!("WX-DynamicDesktop {} on Windows build {}", env!("WXDD_VERSION"), compat::build()));
    theme::init(compat::build());
    startup::follow_exe();
    update::start();
    if let Err(error) = start() {
        log::write(&format!("stopped: {error}"));
    }
    guard::leaving();
    TRAY.with(|t| t.take());
    WALLPAPER.with(|w| {
        let mut w = w.borrow_mut();
        w.detach();
        // Not left to thread exit, where Direct3D can hang waiting for its own threads.
        w.renderer = None;
        w.proven();
        w.lock_screen.finish();
        log::write(&format!("closed after {} frames", w.frames));
    });
    guard::end()
}

fn start() -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(layer_proc),
            hInstance: instance,
            lpszClassName: desktop::LAYER_CLASS,
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(control_proc),
            hInstance: instance,
            lpszClassName: w!("WXDynamicDesktop"),
            ..Default::default()
        });
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        // Hidden but top-level: message-only windows do not receive broadcasts.
        let control = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("WXDynamicDesktop"),
            w!("WX-DynamicDesktop"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        // Run as administrator, it would not hear these from ordinary programs: that Explorer
        // has restarted, that the installer wants it closed, and that it was opened again.
        for message in [TASKBAR_CREATED.get(), tray::MESSAGE, WM_CLOSE, OPENED_AGAIN] {
            let _ = ChangeWindowMessageFilterEx(control, message, MSGFLT_ALLOW, None);
        }
        let tray = Tray::new(control)?;
        TRAY.with(|t| *t.borrow_mut() = Some(tray));

        let alarm = Alarm::new()?;
        let mut next = Instant::now();
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    let _ = SetPropW(control, CLOSING, Some(HANDLE(control.0)));
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                next = Instant::now();
            }
            // News of the window in front can come with every move of the mouse. It gets in
            // without a message, and mostly changes nothing.
            if Instant::now() >= next || pace::urgent() {
                next = Instant::now() + tick();
            }
            let frames = WALLPAPER.with(|w| w.try_borrow().map_or(Vec::new(), |w| w.waiting_for()));
            if let Some(frame) = alarm.wait(next.saturating_duration_since(Instant::now()), &frames)? {
                WALLPAPER.with(|w| {
                    if let Ok(w) = w.try_borrow() {
                        let mut screens = w.attached.iter().flat_map(|a| &a.screens);
                        if let Some(screen) = screens.find(|s| s.surface.ready() == Some(frame)) {
                            screen.surface.was_asked();
                        }
                    }
                });
                next = Instant::now();
            }
        }
    }
}

/// Waits for a time, for a message or for a monitor, whichever comes first. Ordinary waits are
/// only good to 16 ms, which turns 30 frames a second into 20.
pub struct Alarm(Owned<HANDLE>);

impl Alarm {
    pub fn new() -> Result<Alarm> {
        let access = TIMER_ALL_ACCESS.0;
        unsafe {
            let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, access)
                // Windows 10 before 1803 has only the ordinary kind.
                .or_else(|_| CreateWaitableTimerExW(None, None, 0, access))?;
            Ok(Alarm(Owned::new(timer)))
        }
    }

    /// Returns which of `frames` ended the wait, if one did. It counts as asked for then.
    pub fn wait(&self, wait: Duration, frames: &[HANDLE]) -> Result<Option<HANDLE>> {
        let due = -((wait.as_nanos() / 100) as i64).max(1);
        // Windows waits for no more than 63 things at a time.
        let handles: Vec<HANDLE> = frames.iter().copied().take(62).chain([*self.0]).collect();
        unsafe {
            SetWaitableTimer(*self.0, &due, 0, None, None, false)?;
            let ended = MsgWaitForMultipleObjectsEx(Some(&handles), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let which = ended.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            Ok(handles[..handles.len() - 1].get(which).copied())
        }
    }
}

unsafe fn open_menu(control: HWND) {
    if MENU_OPEN.replace(true) {
        // What the last choice opened may be lost behind other windows.
        tray::bring_back(control);
        return;
    }
    // The open menu runs its own message loop; the timer keeps the sky moving.
    SetTimer(Some(control), MENU_TIMER, USER_TIMER_MINIMUM, None);
    let chosen = tray::menu(control);
    let _ = KillTimer(Some(control), MENU_TIMER);
    MENU_OPEN.set(false);
    match chosen {
        Command::Quit => PostQuitMessage(0),
        Command::SettingsChanged => RELOAD.set(true),
        Command::None => {}
    }
}

unsafe extern "system" fn control_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    pace::on_message(hwnd, msg, wp, lp);
    match msg {
        tray::MESSAGE => {
            let event = lp.0 as u32 & 0xFFFF;
            // Enter or Space on the icon, which can be reported twice.
            if matches!(event, WM_CONTEXTMENU | WM_LBUTTONUP | NIN_KEYSELECT) {
                open_menu(hwnd);
            }
        }
        OPENED_AGAIN => {
            log::write("opened again");
            open_menu(hwnd);
        }
        WM_TIMER => {
            tick();
        }
        WM_DISPLAYCHANGE => {
            let now = Instant::now();
            let began = CHANGING.get().map(|(first, _)| first);
            if began.is_none() {
                log::write("displays changed");
            }
            CHANGING.set(Some((began.unwrap_or(now), now)));
        }
        WM_CLOSE => {
            // An open menu would hold on until it is dismissed.
            let _ = EndMenu();
            PostQuitMessage(0)
        }
        WM_ENDSESSION if wp.0 != 0 => {
            let _ = EndMenu();
            PostQuitMessage(0)
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
            log::write("Explorer restarted");
            TRAY.with(|t| {
                if let Ok(t) = t.try_borrow() {
                    if let Some(t) = t.as_ref() {
                        t.show();
                    }
                }
            });
            // Not a rebuild: ours went with the old desktop, or are in the new one already
            // because the check every two seconds was quicker than this message.
            CHECK_NOW.set(true);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe extern "system" fn layer_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Clicks belong to the desktop.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
