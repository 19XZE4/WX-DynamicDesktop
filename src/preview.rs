//! `--preview`: an ordinary window that shows the sky at any moment of the year.
//! Drag the time, or press Play to see a day go by in 40 seconds. Owner: stage 2.
//!
//! Optional: `lat=51.5 lon=-0.1`. Without them, a place is guessed from the time zone.

use std::cell::RefCell;
use std::time::Instant;

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateFontIndirectW, DeleteObject, GetSysColorBrush, COLOR_BTNFACE, HFONT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::render::{Renderer, Surface};
use crate::state::{Conditions, Place, Scene};
use crate::{astro, log, state};

const PLAY: usize = 1;
const NOW: usize = 2;
const TIMER: usize = 1;
const TBM_GETPOS: u32 = WM_USER; // missing from the windows crate
/// Minutes of sky per second while playing.
const SPEED: f64 = 1440.0 / 40.0;
const DAY: f64 = 86400.0;

thread_local! {
    static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

struct Preview {
    window: HWND,
    time: HWND,
    date: HWND,
    play: HWND,
    now: HWND,
    text: HWND,
    font: HFONT,
    renderer: Renderer,
    /// The picture has its own child window, replaced whenever the size changes.
    picture: Option<(HWND, Surface, (i32, i32))>,

    place: Place,
    /// Seconds to add to UTC for the clock shown.
    offset: f64,
    /// 1 January of the year shown, in clock time.
    year: f64,
    /// Day of the year from 0, and minutes since midnight.
    day: i32,
    minutes: f64,
    playing: bool,
    /// What the weather picker chose.
    weather: Conditions,

    seconds: f64,
    drift: [f32; 2],
    last: Instant,
}

impl Preview {
    fn unix(&self) -> f64 {
        self.year + self.day as f64 * DAY + self.minutes * 60.0 - self.offset
    }

    fn set_now(&mut self) {
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64())
            + self.offset;
        let (year, _, _) = civil(clock);
        self.year = days_before(year) as f64 * DAY;
        self.day = ((clock - self.year) / DAY) as i32;
        self.minutes = clock.rem_euclid(DAY) / 60.0;
        self.show_position();
    }

    /// Moves the sliders to the moment shown.
    fn show_position(&self) {
        unsafe {
            for (slider, value) in [(self.time, self.minutes as isize), (self.date, self.day as isize)] {
                SendMessageW(slider, TBM_SETPOS, Some(WPARAM(1)), Some(LPARAM(value)));
            }
        }
    }

    fn slider_moved(&mut self, slider: HWND) {
        let value = unsafe { SendMessageW(slider, TBM_GETPOS, None, None) }.0;
        if slider == self.time {
            self.minutes = value as f64;
            self.set_playing(false);
        } else if slider == self.date {
            self.day = value as i32;
        }
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        let label = if playing { w!("Pause") } else { w!("Play day") };
        unsafe {
            let _ = SetWindowTextW(self.play, label);
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let passed = (now - self.last).as_secs_f64().min(0.25);
        self.last = now;
        self.seconds += passed;
        if self.playing {
            self.minutes += passed * SPEED;
            if self.minutes >= 1440.0 {
                self.minutes -= 1440.0;
                self.day = (self.day + 1) % 365;
            }
            self.show_position();
        }
        let wind = state::screen_wind(&self.weather);
        self.drift[0] += wind[0] * passed as f32;
        self.drift[1] += wind[1] * passed as f32;

        if let Err(error) = self.draw() {
            log::write(&format!("preview: {error}"));
            self.drop_picture();
            if let Ok(renderer) = Renderer::new() {
                self.renderer = renderer;
            }
        }
    }

    fn draw(&mut self) -> Result<()> {
        let celestial = astro::celestial(self.unix(), self.place);
        let (_, month, day) = civil(self.year + self.day as f64 * DAY);
        let minutes = self.minutes as i32;
        let text = HSTRING::from(format!(
            "{:02}:{:02}   {} {}   sun {:.0}\u{b0}",
            minutes / 60, minutes % 60, day, MONTHS[month as usize - 1], celestial.sun_altitude
        ));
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
            time: self.seconds.rem_euclid(3600.0) as f32,
            celestial,
            weather: self.weather,
            drift: self.drift,
            lightning: true,
        };
        let (_, surface, _) = self.picture.as_ref().unwrap();
        self.renderer.draw(surface, &scene)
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

    /// Puts the controls in one row along the bottom. A weather picker goes between the
    /// text and the date: add its width to `right` and place it like the others.
    fn lay_out(&mut self) {
        let (width, height) = self.client();
        let s = |v| self.scale(v);
        let (y, h) = (height - s(BAR) + s(8), s(28));
        let right = s(210);
        let mut x = s(8);
        let mut put = |window: HWND, wide: i32| unsafe {
            let _ = SetWindowPos(window, None, x, y, wide, h, SWP_NOZORDER | SWP_NOACTIVATE);
            x += wide + s(8);
        };
        put(self.play, s(76));
        put(self.now, s(52));
        let sliders = (width - s(76 + 52 + 8 * 6) - right).max(s(160));
        put(self.time, sliders * 2 / 3);
        put(self.date, sliders / 3);
        put(self.text, right);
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
            for control in [self.play, self.now, self.text] {
                SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            }
            let _ = DeleteObject(std::mem::replace(&mut self.font, font).into());
        }
    }
}

/// Height of the row of controls, before scaling.
const BAR: i32 = 44;
const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn run() {
    if let Err(error) = start() {
        log::write(&format!("preview: {error}"));
    }
    PREVIEW.with(|p| p.take());
}

fn start() -> Result<()> {
    let mut place = None::<Place>;
    for argument in std::env::args().skip(2) {
        let Some((key, value)) = argument.split_once('=') else { continue };
        let Ok(value) = value.parse::<f64>() else { continue };
        let place = place.get_or_insert(Place { latitude: 40.0, longitude: 0.0 });
        match key {
            "lat" => place.latitude = value.clamp(-90.0, 90.0),
            "lon" => place.longitude = value.clamp(-180.0, 180.0),
            _ => {}
        }
    }
    let offset = match place {
        // To the nearest hour, as most time zones do.
        Some(place) => (place.longitude / 15.0).round() * 3600.0,
        None => utc_offset(),
    };
    let place = place.unwrap_or(Place { latitude: 40.0, longitude: offset / 240.0 });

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
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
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
            CW_USEDEFAULT, CW_USEDEFAULT, 1280, 800, None, None, Some(instance), None,
        )?;
        let control = |class: PCWSTR, text: PCWSTR, style: u32, id: usize| {
            CreateWindowExW(
                Default::default(), class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                0, 0, 0, 0, Some(window), Some(HMENU(id as *mut _)), Some(instance), None,
            )
        };
        let tab = WS_TABSTOP.0;
        let slider = |last: isize, page: isize| -> Result<HWND> {
            let bar = control(TRACKBAR_CLASSW, PCWSTR::null(), tab | TBS_NOTICKS, 0)?;
            SendMessageW(bar, TBM_SETRANGEMAX, Some(WPARAM(0)), Some(LPARAM(last)));
            SendMessageW(bar, TBM_SETPAGESIZE, None, Some(LPARAM(page)));
            Ok(bar)
        };
        let mut preview = Preview {
            window,
            play: control(w!("BUTTON"), w!("Play day"), tab, PLAY)?,
            now: control(w!("BUTTON"), w!("Now"), tab, NOW)?,
            time: slider(1439, 60)?,
            date: slider(364, 30)?,
            text: control(w!("STATIC"), PCWSTR::null(), 0x200, 0)?, // SS_CENTERIMAGE
            font: HFONT::default(),
            renderer: Renderer::new()?,
            picture: None,
            place,
            offset,
            year: 0.0,
            day: 0,
            minutes: 0.0,
            playing: false,
            weather: Conditions::default(),
            seconds: 0.0,
            drift: [0.0; 2],
            last: Instant::now(),
        };
        log::write(&format!("preview: {} at {place:?}", preview.renderer.adapter));
        preview.set_now();
        preview.set_font();
        preview.lay_out();
        PREVIEW.with(|p| *p.borrow_mut() = Some(preview));
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        // A timer rather than a loop, so that it keeps going while the window is dragged.
        SetTimer(Some(window), TIMER, 15, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !IsDialogMessageW(window, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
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
        WM_HSCROLL => with(|p| p.slider_moved(HWND(lp.0 as *mut _))),
        WM_COMMAND => with(|p| match wp.0 & 0xFFFF {
            PLAY => p.set_playing(!p.playing),
            NOW => {
                p.set_playing(false);
                p.set_now();
            }
            _ => {}
        }),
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

/// The PC's clock minus UTC, in seconds.
fn utc_offset() -> f64 {
    let mut zone = TIME_ZONE_INFORMATION::default();
    let kind = unsafe { GetTimeZoneInformation(&mut zone) };
    // 2 means that daylight saving time is on.
    let extra = if kind == 2 { zone.DaylightBias } else { zone.StandardBias };
    -((zone.Bias + extra) as f64) * 60.0
}

/// Days from 1970 to 1 January of a year.
fn days_before(year: i64) -> i64 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400 - 719162
}

/// Year, month and day of a clock time in seconds since 1970.
fn civil(clock: f64) -> (i64, i64, i64) {
    let days = (clock / DAY).floor() as i64;
    let mut year = 1970 + days / 366;
    while days_before(year + 1) <= days {
        year += 1;
    }
    let leap = days_before(year + 1) - days_before(year) == 366;
    let mut left = days - days_before(year);
    let mut month = 1;
    for length in [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if left < length {
            break;
        }
        left -= length;
        month += 1;
    }
    (year, month, left + 1)
}
