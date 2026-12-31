//! Ties the pieces together: one hidden window for messages, one loop that draws.
//! Owner: the skeleton.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, Error, Owned, Result};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
    INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::desktop::{self, Layer};
use crate::live::Live;
use crate::lockscreen::LockScreen;
use crate::{guard, log};
use crate::quality::{self, Governor};
use crate::recovery::{self, Recovery};
use crate::render::{Renderer, Surface};
use crate::settings::{Monitors, Settings};
use crate::span::{self, Edges, View};
use crate::state::{Blend, Conditions, Place, Scene};
use crate::tray::{self, Command, Tray};
use crate::usage::{self, Meter};
use crate::{astro, fault, pace, startup, theme};

/// Longest wait between turns of the loop, so that paused monitors notice they can go on.
const IDLE: Duration = Duration::from_secs(1);
/// Longer than the wait between two frames of a moving sky.
const TOGETHER: Duration = Duration::from_millis(100);
const CHECK: Duration = Duration::from_secs(2);
/// Frames further apart than this are a held picture, not movement.
const HELD: Duration = Duration::from_secs(2);
/// How often the log says what the app is using: soon after starting, then now and then.
const FIRST_USAGE: Duration = Duration::from_secs(60);
const USAGE: Duration = Duration::from_secs(600);
/// After drawing for this long, the graphics are not going to take the app down.
const PROVEN: Duration = Duration::from_secs(60);
/// When a frame was not taken, the next try.
const BUSY: Duration = Duration::from_millis(8);
const MENU_TIMER: usize = 1;
/// From shellapi.h.
const NIN_KEYSELECT: u32 = WM_USER + 1;

thread_local! {
    static WALLPAPER: RefCell<Wallpaper> = RefCell::new(Wallpaper::new());
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    // Plain cells, because the window procedure can run in the middle of a tick.
    static REBUILD: Cell<bool> = const { Cell::new(false) };
    static CHECK_NOW: Cell<bool> = const { Cell::new(false) };
    static RELOAD: Cell<bool> = const { Cell::new(false) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

struct Attached {
    layer: Layer,
    windows: Vec<HWND>,
    screens: Vec<Screen>,
}

struct Screen {
    monitor: RECT,
    view: View,
    /// `Scene::ground` on this monitor.
    ground: f32,
    surface: Surface,
    next_frame: Instant,
}

struct Wallpaper {
    settings: Settings,
    live: Live,
    lock_screen: LockScreen,
    blend: Blend,
    /// The weather in the last frame.
    shown: Conditions,
    renderer: Option<Renderer>,
    /// What to do about failures of it.
    recovery: Recovery,
    /// Set while the mark is up that says this start may yet be brought down.
    unproven: Option<Instant>,
    /// The sharpest picture there was memory for.
    sharpest: usize,
    attached: Option<Attached>,
    /// Animation seconds. Only runs while something is drawn, so nothing jumps after a pause.
    time: f32,
    last_scene: Instant,
    frames: u64,
    meter: Meter,
    /// Watches over the drawing time. Comes and goes with the renderer.
    governor: Option<Governor>,
    /// When it last looked, and the drawing time and frames up to then.
    judged: (Instant, (Duration, u32)),
    next_usage: Instant,
    /// Windows were not where they belong when last checked.
    misplaced: bool,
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
            recovery: Recovery::default(),
            unproven: None,
            sharpest: 0,
            attached: None,
            time: 0.0,
            last_scene: now,
            frames: 0,
            meter: Meter::new(None, 0),
            governor: None,
            judged: (now, (Duration::ZERO, 0)),
            next_usage: now + FIRST_USAGE,
            misplaced: false,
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
            }
            // Shown at once, by the frame that a change of settings asks for.
            self.arrange();
        }
        let rebuild = REBUILD.take();
        if rebuild {
            self.detach();
        }
        if CHECK_NOW.take() || rebuild {
            self.next_check = now;
        }
        let checking = now >= self.next_check;
        if checking {
            self.next_check = now + CHECK;
            // The taskbar can move or start hiding itself without a word.
            self.arrange();
            if self.unproven.is_some_and(|since| now.duration_since(since) > PROVEN) {
                self.proven();
            }
            if self.recovery.software_over(now) {
                log::write("trying the graphics card again");
                self.detach();
                self.renderer = None;
            }
            if self.attached.is_some() && !self.healthy() {
                self.detach();
            }
            // Until the next try the person's own wallpaper shows.
            if self.attached.is_none() && self.recovery.ready(now) {
                if let Err(error) = self.attach() {
                    if error != self.last_error {
                        log::write(&format!("not attached, will keep trying: {error}"));
                        self.last_error = error;
                    }
                }
            }
        }
        // Asked afresh, because the setting also turns itself off.
        if checking && self.lock_screen.due(Settings::load().lock_screen) {
            self.renew_lock_screen(now);
        }
        self.keep_to_budget(now);
        if now >= self.next_usage {
            self.next_usage = now + USAGE;
            let over = self.meter.running().as_secs();
            let usage = self.meter.read(self.renderer.as_ref(), self.frames);
            let c = &self.shown;
            log::write(&format!(
                "used over {over} s: {usage}; now cloud {:.1}/{:.1}/{:.1} fog {:.1} rain {:.1} snow {:.1}",
                c.cloud_low, c.cloud_mid, c.cloud_high, c.fog, c.rain, c.snow
            ));
        }
        match self.draw() {
            Ok(wait) => wait,
            Err(error) => {
                self.graphics_failed("drawing", &error);
                IDLE
            }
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
        if self.renderer.is_none() {
            return;
        }
        let scene = self.scene(now.duration_since(self.last_scene).as_secs_f32());
        self.last_scene = now;
        // Nothing else to share the sky with, no taskbar, and no flash that stays.
        let scene = Scene { lightning: false, view: View::default(), ground: 1.0, ..scene };
        let size = ((monitor.right - monitor.left) as u32, (monitor.bottom - monitor.top) as u32);
        match self.renderer.as_ref().unwrap().image(size.0, size.1, &scene) {
            Ok(bgra) => self.lock_screen.show(size, bgra),
            Err(error) => log::write(&format!("no picture for the lock screen: {error}")),
        }
        self.resting = false;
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
        if !attached.screens.iter().map(|s| s.monitor).eq(desktop::monitors()) {
            log::write("windows no longer fit the monitors");
            return false;
        }
        // Explorer can move its own window, and ours with it, after the displays change.
        let mut misplaced = false;
        for (&window, screen) in attached.windows.iter().zip(&attached.screens) {
            if desktop::place_of(window) != Some(screen.monitor) {
                misplaced = true;
                attached.layer.move_back(window, screen.monitor);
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
        let (since, (busy, frames)) = self.judged;
        let passed = now.duration_since(since);
        if passed < Governor::EVERY {
            return;
        }
        self.judged = (now, total);
        if governor.judge(total.0.saturating_sub(busy), total.1.saturating_sub(frames), passed) {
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

    /// The sky as it is now, `real` seconds after the last frame.
    fn scene(&mut self, real: f32) -> Scene {
        // A long gap means the picture was paused or held still: carry on from where the
        // movement stopped.
        let moving = if real > HELD.as_secs_f32() { 0.0 } else { real };
        self.time = (self.time + moving) % 3600.0;
        if self.testing {
            // Noon at the fallback place under a clear sky, so CI knows what to look for.
            let place = Place { latitude: 40.0, longitude: 0.0 };
            return Scene {
                time: self.time,
                celestial: astro::celestial(1_782_043_200.0, place),
                weather: Conditions::default(),
                drift: [0.0; 2],
                air: 0.0,
                lightning: false,
                view: View::default(),
                ground: 1.0,
            };
        }
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let celestial = astro::celestial(unix, self.live.place());
        let weather = self.blend.step(self.live.conditions(unix), celestial.morning_on_left, real, moving);
        self.shown = weather;
        Scene {
            time: self.time,
            celestial,
            weather,
            drift: self.blend.drift,
            air: self.blend.air,
            lightning: self.settings.lightning,
            view: View::default(),
            ground: 1.0, // set for each monitor when it is drawn
        }
    }

    fn attach(&mut self) -> std::result::Result<(), String> {
        let layer = Layer::find()?;
        // After a driver update this may be the software stand-in, or a device that is gone.
        if self.renderer.as_ref().is_some_and(|r| !r.is_current()) {
            self.renderer = None;
        }
        if self.renderer.is_none() {
            self.mark_start();
            let software = self.recovery.software(Instant::now());
            if !software {
                let _ = fault::check("crash").and(fault::check("trap"));
            }
            let renderer = match if software { Renderer::software() } else { Renderer::new() } {
                Ok(renderer) => renderer,
                Err(error) => {
                    self.graphics_failed("Direct3D", &error);
                    return Err(format!("Direct3D: {error}"));
                }
            };
            let start = std::fs::read_to_string(quality_file()).unwrap_or_default();
            let step = quality::remembered(&start, &renderer.adapter);
            // Software drawing starts light and works its way up.
            let step = if renderer.in_software { quality::STEPS.len() - 1 } else { step };
            let governor = Governor::new(quality::budget(renderer.integrated), step, self.sharpest);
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
            self.judged = (Instant::now(), self.time_drawing());
        }
        let scene = self.scene(0.0);
        let renderer = self.renderer.as_ref().unwrap();

        // Stored first, so that a failure halfway still cleans up what was made.
        let attached =
            self.attached.insert(Attached { layer, windows: Vec::new(), screens: Vec::new() });
        let result = (|| -> Result<()> {
            let monitors = desktop::monitors();
            let places = layout(&monitors, self.settings.monitors);
            for (rect, (view, ground)) in monitors.into_iter().zip(places) {
                let hwnd = layer.create_window(rect)?;
                attached.windows.push(hwnd);
                let size = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
                let surface = renderer.surface(hwnd, size)?;
                // Draw before showing, so there is never an empty flash.
                renderer.draw(&surface, &Scene { ground, view, ..scene })?;
                attached.screens.push(Screen { monitor: rect, view, ground, surface, next_frame: Instant::now() });
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                log::write(&format!(
                    "monitor {}x{} at {},{}",
                    size.0, size.1, rect.left, rect.top
                ));
            }
            Ok(())
        })();
        if let Err(error) = result {
            // Explorer may just have gone. Otherwise the device itself may be lost, so the next
            // try starts with a new one.
            if layer.is_there() {
                self.graphics_failed("window or surface", &error);
            } else {
                self.detach();
            }
            return Err(format!("window or surface: {error}"));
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
        for (screen, place) in attached.screens.iter_mut().zip(layout(&monitors, self.settings.monitors)) {
            (screen.view, screen.ground) = place;
        }
    }

    fn draw(&mut self) -> Result<Duration> {
        let now = Instant::now();
        if pace::changed() {
            for screen in self.attached.iter_mut().flat_map(|a| &mut a.screens) {
                screen.next_frame = now;
            }
        }
        let due = |s: &Screen| s.next_frame <= now;
        let Some(attached) = &self.attached else { return Ok(IDLE) };
        if attached.screens.iter().any(due) {
            // In one sky the monitors move together, or things would jump between them.
            let soon = if self.settings.monitors == Monitors::Span { now + TOGETHER } else { now };
            let scene = self.scene(now.duration_since(self.last_scene).as_secs_f32());
            self.last_scene = now;
            let drawn = self.frames;
            let slower = self.governor.as_ref().map_or(1, |g| g.slower());
            if let (Some(renderer), Some(attached)) = (&self.renderer, &mut self.attached) {
                for screen in attached.screens.iter_mut().filter(|s| s.next_frame <= soon) {
                    match pace::interval(screen.monitor, &scene, &self.settings) {
                        Some(wait) => {
                            // A flash of lightning must not stay up in a held picture.
                            let lightning = scene.lightning && wait <= HELD;
                            // Never fewer than one a second: that would look stuck.
                            let wait = (wait * slower).min(IDLE).max(wait);
                            let shown = renderer.draw(&screen.surface, &Scene { lightning, ground: screen.ground, view: screen.view, ..scene })?;
                            if !shown {
                                screen.next_frame = now + BUSY;
                                continue;
                            }
                            // Counted from when it was due, so small delays do not add up.
                            screen.next_frame = (screen.next_frame + wait).max(now);
                            self.frames += 1;
                            self.resting = false;
                        }
                        None => screen.next_frame = now + IDLE,
                    }
                }
                // Every monitor is paused: a game may have better use for the memory.
                let paused = |s: &Screen| pace::interval(s.monitor, &scene, &self.settings).is_none();
                if self.frames == drawn && !self.resting && attached.screens.iter().all(paused) {
                    renderer.rest();
                    self.resting = true;
                }
            }
        }
        let next = self.attached.iter().flat_map(|a| &a.screens).map(|s| s.next_frame).min();
        let now = Instant::now();
        Ok(next.map_or(IDLE, |n| n.saturating_duration_since(now)).min(IDLE))
    }

    fn detach(&mut self) {
        if let Some(attached) = self.attached.take() {
            drop(attached.screens);
            for hwnd in attached.windows {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            attached.layer.repaint();
        }
    }
}

/// The view of each monitor and its `Scene::ground`.
fn layout(monitors: &[RECT], how: Monitors) -> Vec<(View, f32)> {
    let edges: Vec<Edges> = monitors.iter().map(|m| [m.left, m.top, m.right, m.bottom]).collect();
    let views = match how {
        Monitors::Span => span::across(&edges),
        Monitors::Each => span::each(&edges),
    };
    let taskbars: Vec<f32> = monitors.iter().map(|&m| pace::ground(m)).collect();
    let grounds = span::grounds(&edges, &views, &taskbars);
    views.into_iter().zip(grounds).collect()
}

fn quality_file() -> std::path::PathBuf {
    log::path().with_file_name("quality.txt")
}

fn starting_file() -> std::path::PathBuf {
    log::path().with_file_name("starting.txt")
}

fn tick() -> Duration {
    guard::beat();
    WALLPAPER.with(|w| w.try_borrow_mut().map_or(IDLE, |mut w| w.tick()))
}

/// A second copy would fight the first over the desktop. The one that gets this may run.
fn only_copy() -> Option<Owned<HANDLE>> {
    unsafe {
        // An error means that it is there but out of reach: the first was run as administrator.
        let mutex = CreateMutexW(None, true, w!("Local\\WX-DynamicDesktop"));
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        mutex.ok().map(|m| Owned::new(m)).filter(|_| !taken)
    }
}

pub fn run(args: &[String]) {
    // The copy that failed takes a moment to be gone.
    let tries = if guard::takes_over(args) { 100 } else { 1 };
    let only = (0..tries).find_map(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        only_copy()
    });
    if only.is_none() {
        return;
    }
    log::init(log::MAIN);
    guard::start();
    if guard::avoid_graphics_card() {
        log::write("started again without the graphics card");
    }
    log::write(&format!("WX-DynamicDesktop {} on Windows build {}", env!("CARGO_PKG_VERSION"), build()));
    theme::init(build());
    startup::follow_exe();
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
        // Explorer may not send these to an app that was run as administrator, unless allowed.
        for message in [TASKBAR_CREATED.get(), tray::MESSAGE] {
            let _ = ChangeWindowMessageFilterEx(control, message, MSGFLT_ALLOW, None);
        }
        let tray = Tray::new(control)?;
        TRAY.with(|t| *t.borrow_mut() = Some(tray));

        let alarm = Alarm::new()?;
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            alarm.wait(tick())?;
        }
    }
}

/// Waits for a time or for a message, whichever comes first. Ordinary waits are only good
/// to 16 ms, which turns 30 frames a second into 20.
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

    pub fn wait(&self, wait: Duration) -> Result<()> {
        let due = -((wait.as_nanos() / 100) as i64).max(1);
        unsafe {
            SetWaitableTimer(*self.0, &due, 0, None, None, false)?;
            MsgWaitForMultipleObjectsEx(Some(&[*self.0]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        Ok(())
    }
}

unsafe extern "system" fn control_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    pace::on_message(hwnd, msg, wp, lp);
    match msg {
        tray::MESSAGE => {
            let event = lp.0 as u32 & 0xFFFF;
            // Enter or Space on the icon, which can be reported twice.
            let key = event == NIN_KEYSELECT;
            if (event == WM_CONTEXTMENU || event == WM_LBUTTONUP || key) && !MENU_OPEN.replace(true) {
                // The open menu runs its own message loop; the timer keeps the sky moving.
                SetTimer(Some(hwnd), MENU_TIMER, 33, None);
                let chosen = tray::menu(hwnd);
                let _ = KillTimer(Some(hwnd), MENU_TIMER);
                MENU_OPEN.set(false);
                match chosen {
                    Command::Quit => PostQuitMessage(0),
                    Command::SettingsChanged => RELOAD.set(true),
                    Command::None => {}
                }
            }
        }
        WM_TIMER => {
            tick();
        }
        WM_DISPLAYCHANGE => {
            log::write("displays changed");
            REBUILD.set(true);
        }
        WM_CLOSE => {
            // An open menu would hold on until it is dismissed.
            let _ = EndMenu();
            PostQuitMessage(0)
        }
        WM_ENDSESSION if wp.0 != 0 => PostQuitMessage(0),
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

fn build() -> u32 {
    use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetVersionExW(&mut info);
    }
    info.dwBuildNumber
}
