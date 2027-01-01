//! When the sky moves, and when it is not drawn at all. Owner: stage 5.
//! This part watches what Windows is doing; rules.rs makes the decision.
//!
//! State lives in plain cells, because the window procedure can run in the middle of
//! anything else on this thread.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::{w, Owned, BOOL, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::SystemServices::*;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::desktop::{self, class_name};
use crate::rules::{self, Area, Conditions, Pace, Window};
use crate::settings::Settings;

/// Window changes that matter usually announce themselves; this catches the rest.
const LOOK: Duration = Duration::from_secs(1);
/// How long to trust a message that nobody is looking. Then Windows is asked now and again,
/// in case the message that ends it never comes.
const DOUBT: Duration = Duration::from_secs(5);

thread_local! {
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static SWITCHED_AWAY: Cell<bool> = const { Cell::new(false) };
    static DISPLAY_OFF: Cell<bool> = const { Cell::new(false) };
    static ON_BATTERY: Cell<bool> = const { Cell::new(false) };
    /// When the display went off, in GetTickCount milliseconds.
    static OFF_SINCE: Cell<u32> = const { Cell::new(0) };
    static NEXT_DOUBT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The control window, until Windows has agreed to tell it about locking.
    static UNTOLD: Cell<Option<HWND>> = const { Cell::new(None) };
    static PAUSED: Cell<bool> = const { Cell::new(false) };
    static LOOK_NOW: Cell<bool> = const { Cell::new(true) };
    static NEXT_LOOK: Cell<Option<Instant>> = const { Cell::new(None) };
    static ASK_AGAIN: Cell<bool> = const { Cell::new(false) };
    /// Only to log when it changes.
    static PACE: Cell<Option<Pace>> = const { Cell::new(None) };
    // Only touched in changed(), now() and covered(), which the window procedure never calls
    // while they run.
    static SEEN: RefCell<Seen> = const {
        RefCell::new(Seen { open: false, full_screen: false, saver: false, remote: false, monitors: Vec::new() })
    };
}

/// What the last look at the windows found.
#[derive(Clone, PartialEq, Default)]
struct Seen {
    /// There are windows on the desktop.
    open: bool,
    /// A game, film or other full-screen app is in front.
    full_screen: bool,
    saver: bool,
    /// Shown over Remote Desktop.
    remote: bool,
    /// Each monitor, and whether windows or a full-screen app hide it.
    monitors: Vec<(Area, bool)>,
}

/// What the sky should be doing now.
pub fn now(settings: &Settings) -> Pace {
    let pace = Pace::choose(conditions(), settings.battery);
    if PACE.replace(Some(pace)) != Some(pace) {
        crate::log::write(&format!("pace: {pace:?}"));
    }
    pace
}

/// Whether the sky may move for a change of weather while it is at rest.
pub fn plays_changes() -> bool {
    conditions().plays_changes()
}

/// Whether windows hide all of this monitor but its taskbar.
pub fn covered(monitor: RECT) -> bool {
    SEEN.with_borrow(|seen| seen.monitors.iter().any(|&(place, covered)| place == area(monitor) && covered))
}

/// True when something happened that may change the answer of [`now`], so every
/// monitor should be asked again now. Called on every turn of the loop.
pub fn changed() -> bool {
    let mut changed = ASK_AGAIN.take();
    let now = Instant::now();
    if NEXT_DOUBT.get().is_some_and(|next| now >= next) {
        NEXT_DOUBT.set((away() || UNTOLD.get().is_some()).then_some(now + DOUBT));
        listen();
        doubt(session(), input_since_off());
        changed |= ASK_AGAIN.take();
    }
    // Nothing to look at while away.
    if !away() && (LOOK_NOW.take() || NEXT_LOOK.get().is_none_or(|next| now >= next)) {
        NEXT_LOOK.set(Some(now + LOOK));
        let windows = opaque_windows();
        let filled = full_screen_app();
        let hidden = |m: RECT| filled == Some(area(m)) || rules::covered(work_area(m), &windows);
        let open = open_window();
        let seen = Seen {
            open: open.is_some(),
            full_screen: filled.is_some(),
            saver: screen_saver(),
            remote: unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0,
            monitors: desktop::monitors().into_iter().map(|m| (area(m), hidden(m))).collect(),
        };
        let before = SEEN.replace(seen.clone());
        if before != seen {
            changed = true;
            if before.open != seen.open {
                // Its program says what keeps the sky from moving, if someone wonders.
                crate::log::write(&format!("open window: {}", open.as_deref().unwrap_or("none")));
            }
            let hidden = seen.monitors.iter().filter(|m| m.1).count();
            crate::log::write(&format!(
                "covered: {hidden} of {}, full screen: {}, remote: {}",
                seen.monitors.len(),
                seen.full_screen,
                seen.remote
            ));
        }
    }
    changed
}

/// Not the time for work nobody would miss: a game or film is on, or the screen is off.
pub fn do_not_disturb() -> bool {
    // Nothing is looked at while the PC is locked, so what was in front then does not count.
    let busy = || SEEN.with_borrow(|seen| seen.full_screen || seen.saver);
    DISPLAY_OFF.get() || SWITCHED_AWAY.get() || !away() && busy()
}

/// The next turn of the loop should not wait.
pub fn urgent() -> bool {
    LOOK_NOW.get() && !away() || ASK_AGAIN.get()
}

/// Running on a battery, with the plug out.
pub fn on_battery() -> bool {
    ON_BATTERY.get()
}

/// For changes made in the menu.
pub fn ask_again() {
    ASK_AGAIN.set(true);
}

pub fn paused() -> bool {
    PAUSED.get()
}

/// Deliberately not saved: after a restart the sky moves again.
pub fn set_paused(paused: bool) {
    PAUSED.set(paused);
    ask_again();
}

fn conditions() -> Conditions {
    Conditions {
        away: away() || SEEN.with_borrow(|seen| seen.saver),
        open: SEEN.with_borrow(|seen| seen.open),
        paused: paused(),
        remote: SEEN.with_borrow(|seen| seen.remote),
        on_battery: ON_BATTERY.get(),
    }
}

/// Registrations last as long as the control window, which is as long as the app.
fn start(control: HWND) {
    unsafe {
        UNTOLD.set(Some(control));
        listen();
        if UNTOLD.get().is_some() {
            crate::log::write("Windows won't say yet when the PC is locked, will keep asking");
            NEXT_DOUBT.set(Some(Instant::now() + DOUBT));
        }
        // Started behind the lock screen, for example by an update.
        if let Some(session) = session() {
            note(&LOCKED, session.locked, "locked");
            note(&SWITCHED_AWAY, !session.on_screen, "switched away");
        }
        // Windows answers each of these at once with the current state. The display is this
        // session's own: the PC's screen can be off while someone looks on over Remote Desktop.
        for setting in [GUID_SESSION_DISPLAY_STATUS, GUID_ACDC_POWER_SOURCE] {
            let _ = RegisterPowerSettingNotification(
                HANDLE(control.0),
                &setting,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
        }
        // From a new foreground window, through moving and sizing, to minimizing.
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(windows_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
    }
}

/// Asks to be told about locking and switching users. Just after signing in, Windows may not
/// be ready to.
fn listen() {
    if let Some(control) = UNTOLD.get() {
        if unsafe { WTSRegisterSessionNotification(control, NOTIFY_FOR_THIS_SESSION) }.is_ok() {
            UNTOLD.set(None);
        }
    }
}

struct Session {
    locked: bool,
    on_screen: bool,
}

/// What Windows says about this session when asked, or None if it won't say.
fn session() -> Option<Session> {
    unsafe {
        let (mut data, mut bytes) = (PWSTR::null(), 0);
        let current = WTS_CURRENT_SESSION;
        WTSQuerySessionInformationW(None, current, WTSSessionInfoEx, &mut data, &mut bytes).ok()?;
        let info = data.0 as *const WTSINFOEXW;
        let known = !info.is_null() && bytes as usize >= size_of::<WTSINFOEXW>() && (*info).Level == 1;
        let session = known.then(|| {
            let info = (*info).Data.WTSInfoExLevel1;
            Session {
                locked: info.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK,
                on_screen: info.SessionState == WTSActive,
            }
        });
        WTSFreeMemory(data.0 as *mut c_void);
        session
    }
}

/// Someone has used the mouse or keyboard since the display went off, which turns it on.
fn input_since_off() -> bool {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    // The press that turned it off can count too, so not right away. The clock wraps around.
    unsafe { GetLastInputInfo(&mut last) }.as_bool()
        && last.dwTime.wrapping_sub(OFF_SINCE.get()) as i32 > 2000
}

/// Only ever ends being away. The other mistake costs a little power, while a sky that
/// stays stopped looks broken.
fn doubt(session: Option<Session>, input_since_off: bool) {
    if let Some(session) = session {
        if !session.locked {
            note(&LOCKED, false, "locked");
        }
        if session.on_screen {
            note(&SWITCHED_AWAY, false, "switched away");
        }
    }
    if input_since_off && !LOCKED.get() && !SWITCHED_AWAY.get() {
        note(&DISPLAY_OFF, false, "display off");
    }
}

/// Nobody can see the desktop: locked, another person's turn, or the display is off.
pub fn away() -> bool {
    LOCKED.get() || SWITCHED_AWAY.get() || DISPLAY_OFF.get()
}

/// Sees every message the hidden control window gets. Can run in the middle of a frame.
///
/// # Safety
/// `lp` must be what Windows sent with the message.
pub unsafe fn on_message(control: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
    match msg {
        WM_CREATE => start(control),
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => note(&LOCKED, true, "locked"),
            WTS_SESSION_UNLOCK => note(&LOCKED, false, "locked"),
            WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => {
                note(&SWITCHED_AWAY, true, "switched away")
            }
            WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => {
                note(&SWITCHED_AWAY, false, "switched away")
            }
            _ => {}
        },
        WM_POWERBROADCAST if wp.0 as u32 == PBT_POWERSETTINGCHANGE && lp.0 != 0 => {
            let setting = &*(lp.0 as *const POWERBROADCAST_SETTING);
            if setting.DataLength as usize >= size_of::<u32>() {
                let value = (&raw const setting.Data).cast::<u32>().read_unaligned();
                if setting.PowerSetting == GUID_SESSION_DISPLAY_STATUS {
                    // 0 is off, 1 on, 2 dimmed.
                    if value == 0 {
                        OFF_SINCE.set(GetTickCount());
                    }
                    note(&DISPLAY_OFF, value == 0, "display off");
                } else if setting.PowerSetting == GUID_ACDC_POWER_SOURCE {
                    // 0 is mains, 1 battery, 2 a short-lived source such as a UPS.
                    note(&ON_BATTERY, value != 0, "on battery");
                }
            }
        }
        // The plug can change while the PC sleeps, when nobody is told.
        WM_POWERBROADCAST
            if matches!(wp.0 as u32, PBT_APMPOWERSTATUSCHANGE | PBT_APMRESUMEAUTOMATIC) =>
        {
            LOOK_NOW.set(true);
            ask_again();
            let mut power = SYSTEM_POWER_STATUS::default();
            // 0 is unplugged, 1 plugged in, 255 unknown.
            if GetSystemPowerStatus(&mut power).is_ok() && power.ACLineStatus <= 1 {
                note(&ON_BATTERY, power.ACLineStatus == 0, "on battery");
            }
        }
        _ => {}
    }
}

fn note(cell: &'static std::thread::LocalKey<Cell<bool>>, now: bool, what: &str) {
    if cell.replace(now) != now {
        LOOK_NOW.set(true);
        ask_again();
        if away() {
            NEXT_DOUBT.set(Some(Instant::now() + DOUBT));
        }
        crate::log::write(&format!("{what}: {}", if now { "yes" } else { "no" }));
    }
}

unsafe extern "system" fn windows_changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    LOOK_NOW.set(true);
}

fn screen_saver() -> bool {
    let mut running = BOOL::default();
    let out = Some(&mut running as *mut _ as *mut c_void);
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let known = unsafe { SystemParametersInfoW(SPI_GETSCREENSAVERRUNNING, 0, out, flags) };
    known.is_ok() && running.as_bool()
}

/// The monitor of a game in exclusive full screen, or of any app in front that fills all of it.
fn full_screen_app() -> Option<Area> {
    unsafe {
        let state = SHQueryUserNotificationState();
        let front = GetForegroundWindow();
        let mut info = monitor_info();
        let known = GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let monitor = known.as_bool().then(|| area(info.rcMonitor))?;
        if state == Ok(QUNS_RUNNING_D3D_FULL_SCREEN) {
            return Some(monitor);
        }
        // Not enough by itself: overlays can leave Windows saying "busy" for good.
        let busy = state == Ok(QUNS_BUSY);
        if front.is_invalid() || !hides_what_is_behind(front) {
            return None;
        }
        // Windows doesn't call every borderless game busy. A title bar means it is only
        // maximized, on a desktop whose taskbar hides itself.
        let style = WINDOW_STYLE(GetWindowLongPtrW(front, GWL_STYLE) as u32);
        if !busy && style.contains(WS_CAPTION) {
            return None;
        }
        frame(front).filter(|&f| rules::covered(monitor, &[f])).map(|_| monitor)
    }
}

/// The program of the first window found that is open on the desktop, if any is.
fn open_window() -> Option<String> {
    unsafe extern "system" fn look(hwnd: HWND, out: LPARAM) -> BOOL {
        let found = &mut *(out.0 as *mut Option<String>);
        *found = program_if_open(hwnd);
        found.is_none().into()
    }
    let mut found = None;
    unsafe {
        // An error only means that the search ended early.
        let _ = EnumWindows(Some(look), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

unsafe fn program_if_open(hwnd: HWND) -> Option<String> {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || cloaked(hwnd) {
        return None;
    }
    let frame = frame(hwnd)?;
    let place = RECT { left: frame.left, top: frame.top, right: frame.right, bottom: frame.bottom };
    if MonitorFromRect(&place, MONITOR_DEFAULTTONULL).is_invalid() {
        return None;
    }
    let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
    let more = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
    let (mut alpha, mut flags) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    if more.contains(WS_EX_LAYERED) {
        let _ = GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags));
    }
    let invisible = flags.contains(LWA_ALPHA) && alpha == 0;
    let in_taskbar = more.contains(WS_EX_APPWINDOW);
    let class = class_name(hwnd);
    let (mut process, mut shell) = (0, 0);
    GetWindowThreadProcessId(hwnd, Some(&mut process));
    GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
    let mut window = Window {
        class: &class,
        program: "",
        title: "",
        shell: process != 0 && process == shell,
        tool: more.contains(WS_EX_TOOLWINDOW) && !in_taskbar,
        framed: style.contains(WS_CAPTION) || style.contains(WS_THICKFRAME),
        overlay: invisible || more.contains(WS_EX_TRANSPARENT) || more.contains(WS_EX_NOACTIVATE) && !in_taskbar,
        size: (frame.right - frame.left, frame.bottom - frame.top),
    };
    // Most windows are settled before their program has to be looked up.
    if !window.is_open() {
        return None;
    }
    // The frame of a Store app belongs to Windows, and the app is inside it.
    if class == "ApplicationFrameWindow" {
        if let Ok(app) = FindWindowExW(Some(hwnd), None, w!("Windows.UI.Core.CoreWindow"), None) {
            GetWindowThreadProcessId(app, Some(&mut process));
        }
    }
    let program = program(process).unwrap_or_else(|| "unknown".into());
    let mut title = [0u16; 128];
    // Asks Windows, not the program, so one that hangs does not hold this up.
    let length = GetWindowTextW(hwnd, &mut title).max(0) as usize;
    let title = String::from_utf16_lossy(&title[..length]);
    (window.program, window.title) = (&program, &title);
    window.is_open().then_some(program)
}

/// The name of a process's file, in small letters.
fn program(process: u32) -> Option<String> {
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).ok()?;
        let path = String::from_utf16_lossy(&path[..length as usize]);
        path.rsplit('\\').next().map(str::to_lowercase)
    }
}

/// On another virtual desktop, or a suspended Store app.
unsafe fn cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let out = &mut cloaked as *mut _ as *mut c_void;
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, out, size_of::<u32>() as u32);
    cloaked != 0
}

fn opaque_windows() -> Vec<Area> {
    unsafe extern "system" fn add(hwnd: HWND, out: LPARAM) -> BOOL {
        if hides_what_is_behind(hwnd) {
            if let Some(frame) = frame(hwnd) {
                (*(out.0 as *mut Vec<Area>)).push(frame);
            }
        }
        true.into()
    }
    let mut list: Vec<Area> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// When in doubt the answer is no: drawing unseen costs a little.
unsafe fn hides_what_is_behind(hwnd: HWND) -> bool {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return false;
    }
    // Overlays, such as graphics driver ones, can fill the screen and be see-through.
    let style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
    if style.contains(WS_EX_TRANSPARENT)
        || style.contains(WS_EX_NOACTIVATE)
        || style.contains(WS_EX_TOOLWINDOW)
    {
        return false;
    }
    if style.contains(WS_EX_LAYERED) {
        let (mut alpha, mut flags) = (0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        let known = GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags));
        if known.is_err() || flags != LWA_ALPHA || alpha != 255 {
            return false;
        }
    }
    // The desktop itself (#32769 is the root window, in front when nothing else is), and
    // see-through parts of Windows that can fill the screen: Start, search and notifications,
    // then Alt+Tab and Task View. A Store app's own top-level window has another class.
    !cloaked(hwnd)
        && !matches!(
            class_name(hwnd).as_str(),
            "Progman" | "WorkerW" | "#32769" | "Windows.UI.Core.CoreWindow"
                | "XamlExplorerHostIslandWindow"
        )
}

/// What the window visibly fills, without the invisible resize borders around it.
unsafe fn frame(hwnd: HWND) -> Option<Area> {
    let mut rect = RECT::default();
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut _ as *mut c_void,
        size_of::<RECT>() as u32,
    )
    .ok()?;
    Some(area(rect))
}

/// The monitor without its taskbar, which a maximized window leaves free.
fn work_area(monitor: RECT) -> Area {
    unsafe {
        let mut info = monitor_info();
        let handle = MonitorFromRect(&monitor, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(handle, &mut info).as_bool() {
            area(info.rcWork)
        } else {
            area(monitor)
        }
    }
}

fn monitor_info() -> MONITORINFO {
    MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }
}

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Windows sends when the power source changes.
    fn plug(source: u32) {
        #[repr(C)]
        struct Message(windows::core::GUID, u32, u32);
        let message = Message(GUID_ACDC_POWER_SOURCE, 4, source);
        let lp = LPARAM(&message as *const Message as isize);
        let wp = WPARAM(PBT_POWERSETTINGCHANGE as usize);
        unsafe { on_message(HWND::default(), WM_POWERBROADCAST, wp, lp) };
    }

    #[test]
    fn unplugging_freezes_and_plugging_in_resumes_at_once() {
        let settings = Settings::default();
        changed();
        // Whatever is open on this desktop.
        let pace = || Pace::choose(Conditions { open: false, ..conditions() }, settings.battery);
        assert_eq!(pace(), Pace::Full);
        plug(1);
        assert!(changed(), "the sky is asked again in the next turn of the loop");
        assert_eq!(pace(), Pace::Still);
        assert!(!changed());
        plug(0);
        assert!(changed());
        assert_eq!(pace(), Pace::Full);
    }

    #[test]
    fn a_missed_message_does_not_stop_the_sky_for_good() {
        let open = || Some(Session { locked: false, on_screen: true });
        let session = |event: u32| unsafe {
            on_message(HWND::default(), WM_WTSSESSION_CHANGE, WPARAM(event as usize), LPARAM(0))
        };
        session(WTS_SESSION_LOCK);
        session(WTS_CONSOLE_DISCONNECT);
        assert!(away() && NEXT_DOUBT.get().is_some());
        doubt(None, true);
        doubt(Some(Session { locked: true, on_screen: false }), true);
        assert!(away(), "still away when Windows says so, or nothing");
        doubt(open(), false);
        assert!(!away());

        note(&DISPLAY_OFF, true, "display off");
        doubt(open(), false);
        assert!(away());
        doubt(open(), true);
        assert!(!away());
    }
}
