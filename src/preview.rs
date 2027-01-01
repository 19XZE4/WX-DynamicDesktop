//! `--preview`: an ordinary window that shows each scene of the day in any weather.
//! Pick one and it fades in and plays at its real speed. Owner: stage 2.
//!
//! Optional: `lat=51.5 lon=-0.1`. Without them, it is the place the wallpaper uses.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::core::{w, Error, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::Alarm;
use crate::compat::{AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi};
use crate::live::Live;
use crate::render::{Renderer, Surface};
use crate::settings::Settings;
use crate::sky::{self, scenes};
use crate::state::{Celestial, Conditions, Place, Scene};
use crate::{astro, log, state, theme};

const SCENE: usize = 1;
const WEATHER: usize = 3;
const TIMER: usize = 1;
/// How long a picked scene takes to fade in.
const FADE: f64 = 4.0;
const DAY: f64 = 86400.0;
/// How long to wait for the monitor to ask for a frame before drawing it anyway.
const UNASKED: Duration = Duration::from_millis(100);
/// How long to wait after graphics fail before starting them again.
const RETRY: Duration = Duration::from_secs(2);

thread_local! {
    static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
    // Plain, because controls ask for their colours in the middle of a tick.
    static DARK: Cell<bool> = const { Cell::new(false) };
}

struct Preview {
    window: HWND,
    scene: HWND,
    picker: HWND,
    text: HWND,
    /// The list that the keyboard works.
    focus: HWND,
    font: HFONT,
    renderer: Renderer,
    /// The picture has its own child window, replaced whenever the size changes.
    picture: Option<(HWND, Surface, (i32, i32))>,

    place: Place,
    /// The scene picked and the moment of today that stands for it, or None for the clock's.
    picked: Option<(usize, f64)>,
    /// What was showing when it was picked, and how long ago that was.
    before: Celestial,
    since: f64,
    /// What the weather picker chose.
    weather: Conditions,
    /// What `weather` is on its way to: the line picked in the list.
    chosen: Conditions,

    /// After a failure, when to try again and what went wrong.
    retry: Option<Instant>,
    last_error: String,

    seconds: f64,
    drift: [f64; 2],
    air: [f32; 2],
    last: Instant,
}

impl Preview {
    /// Starts fading to line `line` of the list: the clock's scene, then each one by name.
    fn pick(&mut self, line: usize) {
        self.before = self.shown();
        self.since = 0.0;
        self.picked = line.checked_sub(1).filter(|&scene| scene < scenes::COUNT).map(|scene| {
            // Midnight by the sun, which knows no time zones and no summer time.
            let east = self.place.longitude * 240.0;
            let midnight = ((now() + east) / DAY).floor() * DAY - east;
            (scene, astro::moment_of(scene, midnight, self.place))
        });
        if matches!(self.picked, Some((scenes::NIGHT, _))) {
            // Nobody should have to wait minutes for the shooting star here.
            let skip = (sky::next_meteor(self.clock()) as f64 - FADE - 3.0).max(0.0);
            self.seconds += skip;
        }
    }

    /// The animation clock, as the wallpaper runs it.
    fn clock(&self) -> f32 {
        self.seconds.rem_euclid(3600.0) as f32
    }

    /// The sky on the screen, part of the way into a fade.
    fn shown(&self) -> Celestial {
        let today = astro::celestial(now(), self.place);
        let mut sky = today;
        if let Some((scene, moment)) = self.picked {
            sky = astro::celestial(moment, self.place);
            sky.scenes = std::array::from_fn(|i| (i == scene) as i32 as f32);
            scenes::raise_sun(&mut sky, scene);
        }
        let t = (self.since / FADE).min(1.0) as f32;
        let t = t * t * (3.0 - 2.0 * t);
        let ease = |a: f32, b: f32| a + (b - a) * t;
        sky.scenes = std::array::from_fn(|i| ease(self.before.scenes[i], sky.scenes[i]));
        sky.sun = std::array::from_fn(|i| ease(self.before.sun[i], sky.sun[i]));
        sky.moon = std::array::from_fn(|i| ease(self.before.moon[i], sky.moon[i]));
        sky.sun_altitude = ease(self.before.sun_altitude, sky.sun_altitude);
        sky
    }

    fn tick(&mut self) {
        let now = Instant::now();
        // The timer is quicker than most monitors.
        let size = self.picture_size();
        let asked = self.picture.as_ref().is_none_or(|(_, surface, drawn)| {
            *drawn != size || surface.ready().is_none() || surface.asked()
        });
        if !asked && now - self.last < UNASKED {
            return;
        }
        let passed = (now - self.last).as_secs_f64().min(0.25);
        self.last = now;
        self.seconds += passed;
        self.since += passed;
        self.weather = self.weather.mix(&self.chosen, 1.0 - (-3.0 * passed as f32).exp());
        let wind = state::screen_wind(&self.weather, self.before.morning_on_left);
        self.drift = state::drifted(self.drift, wind, passed as f32);
        self.air = state::move_air(self.air, &self.weather, passed as f32);

        // Starting graphics takes long enough that trying on every tick would freeze the window.
        if self.retry.is_some_and(|at| at > now) {
            return;
        }
        if self.retry.take().is_some() {
            match renderer() {
                Ok(renderer) => self.renderer = renderer,
                Err(error) => return self.failed(error, now),
            }
        }
        if let Err(error) = self.draw() {
            self.drop_picture();
            self.failed(error, now);
        }
    }

    fn failed(&mut self, error: Error, now: Instant) {
        self.retry = Some(now + RETRY);
        let error = error.to_string();
        if error != self.last_error {
            log::write(&format!("preview, will keep trying: {error}"));
            self.last_error = error;
        }
    }

    fn draw(&mut self) -> Result<()> {
        let celestial = self.shown();
        let text = HSTRING::from(if self.picked.is_none() && self.since > FADE {
            let most = |a: &usize, b: &usize| celestial.scenes[*a].total_cmp(&celestial.scenes[*b]);
            scenes::NAMES[(0..scenes::COUNT).max_by(most).unwrap_or(0)]
        } else {
            ""
        });
        unsafe {
            // Only when it differs, because setting it repaints it.
            let mut shown = [0u16; 64];
            let length = GetWindowTextW(self.text, &mut shown) as usize;
            if shown[..length] != *text {
                let _ = SetWindowTextW(self.text, &text);
            }
        }
        let size = self.picture_size();
        if size.0 <= 0 || size.1 <= 0 {
            return Ok(()); // minimized
        }
        if self.picture.as_ref().is_some_and(|p| p.2 != size) {
            self.drop_picture();
        }
        if self.picture.is_none() {
            let window = unsafe {
                CreateWindowExW(
                    Default::default(), w!("WXPreviewPicture"), None, WS_CHILD | WS_VISIBLE,
                    0, 0, size.0, size.1, Some(self.window), None, None, None,
                )?
            };
            match self.renderer.surface(window, (size.0 as u32, size.1 as u32)) {
                Ok(surface) => self.picture = Some((window, surface, size)),
                Err(error) => {
                    let _ = unsafe { DestroyWindow(window) };
                    return Err(error);
                }
            }
        }
        let scene = Scene {
            time: self.clock(),
            celestial,
            weather: self.weather,
            drift: self.drift.map(|d| d as f32),
            wind: state::screen_wind(&self.weather, self.before.morning_on_left),
            air: self.air,
            lightning: crate::settings::Settings::load().lightning as u32 as f32,
            view: Default::default(),
        };
        let (_, surface, _) = self.picture.as_ref().unwrap();
        let refreshes = if self.renderer.in_software { 2 } else { self.renderer.quality().refreshes };
        self.renderer.draw(surface, &scene, None, refreshes).map(|_| ())
    }

    fn drop_picture(&mut self) {
        if let Some((window, surface, _)) = self.picture.take() {
            drop(surface);
            let _ = unsafe { DestroyWindow(window) };
        }
    }

    fn scale(&self, value: i32) -> i32 {
        value * unsafe { GetDpiForWindow(self.window) } as i32 / 96
    }

    fn client(&self) -> (i32, i32) {
        let mut rect = RECT::default();
        let _ = unsafe { GetClientRect(self.window, &mut rect) };
        (rect.right, rect.bottom)
    }

    /// Everything above the row of controls.
    fn picture_size(&self) -> (i32, i32) {
        let (width, height) = self.client();
        (width, height - self.scale(BAR))
    }

    /// Puts the controls in one row along the bottom.
    fn lay_out(&mut self) {
        let height = self.client().1;
        let s = |v| self.scale(v);
        // Windows makes a closed list as tall as its font needs, and the rest follows that.
        let mut list = RECT::default();
        let _ = unsafe { GetWindowRect(self.scene, &mut list) };
        let tall = list.bottom - list.top;
        let y = height - (s(BAR) + tall) / 2;
        let mut x = s(8);
        let mut put = |window: HWND, wide: i32, tall: i32| unsafe {
            let _ = SetWindowPos(window, None, x, y, wide, tall, SWP_NOZORDER | SWP_NOACTIVATE);
            x += wide + s(8);
        };
        put(self.scene, s(170), s(400)); // The height includes the open list.
        put(self.picker, s(150), s(400));
        put(self.text, s(LABEL), tall);
    }

    fn set_theme(&self) {
        let dark = theme::dark();
        DARK.set(dark);
        theme::title_bar(self.window, dark);
        for list in [self.scene, self.picker] {
            theme::drop_down(list, dark);
        }
        let all = RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN;
        let _ = unsafe { RedrawWindow(Some(self.window), None, None, all) };
    }

    fn set_font(&mut self) {
        let mut metrics =
            NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        unsafe {
            let _ = SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0, metrics.cbSize,
                Some(&mut metrics as *mut _ as *mut _), 0, GetDpiForWindow(self.window),
            );
            let font = CreateFontIndirectW(&metrics.lfMessageFont);
            for control in [self.scene, self.picker, self.text] {
                SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            }
            let _ = DeleteObject(std::mem::replace(&mut self.font, font).into());
        }
    }
}

/// Height of the row of controls, before scaling.
const BAR: i32 = 44;
/// Room for the name of the scene the clock shows.
const LABEL: i32 = 120;
/// The smallest picture and row of controls that still shows everything.
const LEAST: (i32, i32) = (8 + 170 + 8 + 150 + 8 + LABEL + 8, 180 + BAR);

/// The size of the whole window around this much picture and controls, before scaling.
fn outer(window: HWND, (width, height): (i32, i32)) -> (i32, i32) {
    unsafe {
        let dpi = GetDpiForWindow(window);
        let scale = |v: i32| v * dpi as i32 / 96;
        let mut frame = RECT { left: 0, top: 0, right: scale(width), bottom: scale(height) };
        let _ = AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, false, Default::default(), dpi);
        (frame.right - frame.left, frame.bottom - frame.top)
    }
}

/// In the middle of its screen and never larger, so that the controls are in reach.
fn centre(window: HWND) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = info.rcWork;
        let (width, height) = outer(window, (1280, 720 + BAR));
        let (width, height) = (width.min(work.right - work.left), height.min(work.bottom - work.top));
        let (left, top) = ((work.left + work.right - width) / 2, (work.top + work.bottom - height) / 2);
        let _ = SetWindowPos(window, None, left, top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Graphics at the quality the wallpaper has found that this PC can keep up with.
fn renderer() -> Result<Renderer> {
    let card = Settings::load().card.now(false);
    let renderer = Renderer::new(card)?;
    let known = std::fs::read_to_string(crate::app::quality_file()).unwrap_or_default();
    renderer.set_quality(crate::quality::remembered(&known, &renderer.adapter));
    Ok(renderer)
}

pub fn run() {
    if let Err(error) = start() {
        log::write(&format!("preview: {error}"));
    }
    PREVIEW.with(|p| p.take());
}

fn start() -> Result<()> {
    // Opened again from the menu: show the one there is.
    if let Ok(open) = unsafe { FindWindowW(w!("WXPreview"), None) } {
        unsafe {
            if IsIconic(open).as_bool() {
                // Not ShowWindow, which would wait for a preview that has stopped answering.
                let _ = ShowWindowAsync(open, SW_RESTORE);
            }
            let _ = SetForegroundWindow(open);
        }
        return Ok(());
    }
    let mut place = None::<Place>;
    for argument in std::env::args().skip(2) {
        let Some((key, value)) = argument.split_once('=') else { continue };
        let Some(value) = value.parse::<f64>().ok().filter(|v| v.is_finite()) else { continue };
        let place = place.get_or_insert(Place { latitude: 40.0, longitude: 0.0 });
        match key {
            "lat" => place.latitude = value.clamp(-90.0, 90.0),
            "lon" => place.longitude = value.clamp(-180.0, 180.0),
            _ => {}
        }
    }
    let place = place.unwrap_or_else(|| Live::start(&Settings::load()).place());

    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        })
        .ok()?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(instance), PCWSTR(1 as *const u16)).unwrap_or_default(), // see build.rs
            lpszClassName: w!("WXPreview"),
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(picture_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("WXPreviewPicture"),
            ..Default::default()
        });
        let window = CreateWindowExW(
            Default::default(), w!("WXPreview"), w!("Sky preview"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT, CW_USEDEFAULT, 1280, 720, None, None, Some(instance), None,
        )?;
        let control = |class: PCWSTR, text: PCWSTR, style: u32, id: usize| {
            CreateWindowExW(
                Default::default(), class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                0, 0, 0, 0, Some(window), Some(HMENU(id as *mut _)), Some(instance), None,
            )
        };
        let tab = WS_TABSTOP.0;
        let scene = control(w!("COMBOBOX"), PCWSTR::null(), tab | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32, SCENE)?;
        for name in std::iter::once("Live time").chain(scenes::NAMES) {
            let name = HSTRING::from(name);
            SendMessageW(scene, CB_ADDSTRING, None, Some(LPARAM(name.as_ptr() as isize)));
        }
        SendMessageW(scene, CB_SETCURSEL, Some(WPARAM(0)), None);
        let picker = control(w!("COMBOBOX"), PCWSTR::null(), tab | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32, WEATHER)?;
        for (name, _) in crate::weather::presets() {
            let name = HSTRING::from(name);
            SendMessageW(picker, CB_ADDSTRING, None, Some(LPARAM(name.as_ptr() as isize)));
        }
        SendMessageW(picker, CB_SETCURSEL, Some(WPARAM(0)), None);
        let mut preview = Preview {
            window,
            scene,
            picker,
            focus: scene,
            chosen: Conditions::default(),
            text: control(w!("STATIC"), PCWSTR::null(), 0x200, 0)?, // SS_CENTERIMAGE
            font: HFONT::default(),
            renderer: renderer()?,
            picture: None,
            place,
            picked: None,
            before: astro::celestial(now(), place),
            since: FADE,
            weather: Conditions::default(),
            retry: None,
            last_error: String::new(),
            seconds: 0.0,
            drift: crate::state::first_drift(),
            air: [0.0; 2],
            last: Instant::now(),
        };
        log::write(&format!("preview: {} at {place:?}", preview.renderer.adapter));
        centre(window);
        preview.set_theme();
        preview.set_font();
        // The first time only gives the lists their height.
        preview.lay_out();
        preview.lay_out();
        PREVIEW.with(|p| *p.borrow_mut() = Some(preview));
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        // A timer rather than a loop, so that it keeps going while the window is dragged.
        SetTimer(Some(window), TIMER, USER_TIMER_MINIMUM, None);

        // Otherwise a frame is drawn when the monitor asks for one.
        let alarm = Alarm::new()?;
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                if !IsDialogMessageW(window, &msg).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let mut ready = None;
            with(|p| ready = p.picture.as_ref().and_then(|(_, surface, _)| surface.ready()));
            let ready: Vec<HANDLE> = ready.into_iter().collect();
            if alarm.wait(UNASKED, &ready)?.is_some() {
                with(|p| {
                    if let Some((_, surface, _)) = &p.picture {
                        surface.was_asked();
                    }
                    p.tick();
                });
            }
        }
    }
}

/// Runs `act` unless the preview is already busy: creating and moving windows calls back
/// into the window procedure.
fn with(act: impl FnOnce(&mut Preview)) {
    PREVIEW.with(|p| {
        if let Ok(mut p) = p.try_borrow_mut() {
            if let Some(p) = p.as_mut() {
                act(p);
            }
        }
    });
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => with(Preview::tick),
        WM_SIZE => with(|p| {
            p.lay_out();
            p.tick();
        }),
        WM_GETMINMAXINFO => {
            let (x, y) = outer(hwnd, LEAST);
            (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x, y };
        }
        // Windows gives the keyboard to the window itself when it opens and comes back.
        WM_SETFOCUS => {
            let mut list = HWND::default();
            with(|p| list = p.focus);
            let _ = SetFocus(Some(list));
        }
        WM_COMMAND if (wp.0 >> 16) as u32 == CBN_SETFOCUS => with(|p| p.focus = HWND(lp.0 as *mut _)),
        WM_SETTINGCHANGE => with(|p| {
            if theme::dark() != DARK.get() {
                p.set_theme();
            }
        }),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            return LRESULT(colours(HDC(wp.0 as *mut _), msg != WM_CTLCOLORSTATIC).0 as isize);
        }
        WM_ERASEBKGND => {
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let dc = HDC(wp.0 as *mut _);
            FillRect(dc, &client, colours(dc, false));
            return LRESULT(1);
        }
        WM_COMMAND if wp.0 & 0xFFFF == SCENE && (wp.0 >> 16) as u32 == CBN_SELCHANGE => {
            let line = SendMessageW(HWND(lp.0 as *mut _), CB_GETCURSEL, None, None).0;
            with(|p| p.pick(line.max(0) as usize));
        }
        WM_COMMAND if wp.0 & 0xFFFF == WEATHER && (wp.0 >> 16) as u32 == CBN_SELCHANGE => {
            let line = SendMessageW(HWND(lp.0 as *mut _), CB_GETCURSEL, None, None).0;
            if let Some((_, weather)) = crate::weather::presets().get(line.max(0) as usize) {
                with(|p| p.chosen = *weather);
            }
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let (width, height) = (r.right - r.left, r.bottom - r.top);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            with(|p| {
                p.set_font();
                p.lay_out();
            });
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe extern "system" fn picture_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// The colours of the city window, for text and what is behind it.
fn colours(dc: HDC, field: bool) -> HBRUSH {
    let (text, back) = match (DARK.get(), field) {
        (true, true) => (0xFFFFFF, 0x2B2B2B),
        (true, false) => (0xFFFFFF, 0x202020),
        (false, true) => (0x1A1A1A, 0xFFFFFF),
        (false, false) => (0x1A1A1A, 0xF3F3F3),
    };
    unsafe {
        SetTextColor(dc, COLORREF(text));
        SetBkColor(dc, COLORREF(back)); // Lists paint each line on this.
        SetDCBrushColor(dc, COLORREF(back));
        HBRUSH(GetStockObject(DC_BRUSH).0)
    }
}

/// Seconds since 1970, UTC.
fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}
