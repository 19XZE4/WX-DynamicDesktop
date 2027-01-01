//! How often each monitor is redrawn, and when not at all. Owner: stage 5.
//! This part watches what Windows is doing; rules.rs makes the decision.
//!
//! State lives in plain cells, because the window procedure can run in the middle of
//! anything else on this thread.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::desktop::{self, class_name};
use crate::rules::{self, Area, Conditions, Pace};
use crate::settings::Settings;

/// Window changes that matter usually announce themselves; this catches the rest.
const LOOK: Duration = Duration::from_secs(1);
/// While a monitor is covered: how often to check the size of the window in front, in case
/// Windows does not tell, as with programs run as administrator.
const PEEK: Duration = Duration::from_millis(200);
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
    /// Tells of changes in the size of windows of one process, the one in front.
    static WATCH: Cell<(u32, HWINEVENTHOOK)> = const { Cell::new((0, HWINEVENTHOOK(std::ptr::null_mut()))) };
    /// Whether the window in front fills its monitor.
    static FILLS: Cell<bool> = const { Cell::new(false) };
    static LOOK_NOW: Cell<bool> = const { Cell::new(true) };
    static NEXT_LOOK: Cell<Option<Instant>> = const { Cell::new(None) };
    static ASK_AGAIN: Cell<bool> = const { Cell::new(false) };
    // Each monitor's current pace by its corner, only to log when it changes.
    static PACES: RefCell<BTreeMap<(i32, i32), Pace>> = const { RefCell::new(BTreeMap::new()) };
    // Only touched in changed() and of(), which the window procedure never calls
    // while they run.
    static SEEN: RefCell<Seen> = const {
        RefCell::new(Seen { full_screen: false, saver: false, remote: false, monitors: Vec::new() })
    };
}

/// What the last look at the windows found.
#[derive(Clone, PartialEq, Default)]
struct Seen {
    /// A game, film or other full-screen app is in front.
    full_screen: bool,
    saver: bool,
    /// Shown over Remote Desktop.
    remote: bool,
    /// Each monitor, and whether windows or a full-screen app hide it.
    monitors: Vec<(Area, bool)>,
}

/// What this monitor's sky should be doing now.
pub fn of(monitor: RECT, settings: &Settings) -> Pace {
    let covered = settings.pause_covered && SEEN.with_borrow(|seen| {
        seen.monitors.iter().any(|&(place, covered)| place == area(monitor) && covered)
    });
    let pace = Pace::choose(conditions(), covered, settings.battery);
    PACES.with_borrow_mut(|paces| {
        let at = (monitor.left, monitor.top);
        if paces.insert(at, pace) != Some(pace) {
            crate::log::write(&format!("pace at {},{}: {pace:?}", at.0, at.1));
        }
    });
    pace
}

/// True when something happened that may change the answers of [`of`], so every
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
    if patience() == PEEK && unsafe { fills(GetForegroundWindow()) } != FILLS.get() {
        LOOK_NOW.set(true);
    }
    // Nothing to look at while away.
    if !away() && (LOOK_NOW.take() || NEXT_LOOK.get().is_none_or(|next| now >= next)) {
        NEXT_LOOK.set(Some(now + LOOK));
        watch();
        let windows = opaque_windows();
        let filled = full_screen_app();
        let hidden = |m: RECT| filled == Some(area(m)) || rules::covered(work_area(m), &windows);
        let seen = Seen {
            full_screen: filled.is_some(),
            saver: screen_saver(),
            remote: unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0,
            monitors: desktop::monitors().into_iter().map(|m| (area(m), hidden(m))).collect(),
        };
        let before = SEEN.replace(seen.clone());
        if before != seen {
            changed = true;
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


/// The longest wait until [`changed`] should be asked again.
pub fn patience() -> Duration {
    let covered = SEEN.with_borrow(|seen| seen.monitors.iter().any(|m| m.1));
    if covered && !away() { PEEK } else { LOOK }
}

/// The next turn of the loop should not wait.
pub fn urgent() -> bool {
    LOOK_NOW.get() && !away() || ASK_AGAIN.get()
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
        away: SWITCHED_AWAY.get() || DISPLAY_OFF.get(),
        hidden: LOCKED.get() || SEEN.with_borrow(|seen| seen.saver),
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

/// Maximizing a window and back sends none of the messages above, and a second later is too
/// late: the sky would stand still in plain view. Only the window in front is listened to,
/// because every caret and mouse pointer reports its moves in the same way.
fn watch() {
    unsafe {
        let front = GetForegroundWindow();
        FILLS.set(fills(front));
        let mut process = 0;
        GetWindowThreadProcessId(front, Some(&mut process));
        let (before, hook) = WATCH.get();
        if process == before {
            return;
        }
        if !hook.is_invalid() {
            let _ = UnhookWinEvent(hook);
        }
        let hook = if process == 0 { HWINEVENTHOOK::default() } else {
            let event = EVENT_OBJECT_LOCATIONCHANGE;
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            SetWinEventHook(event, event, None, Some(front_resized), process, 0, flags)
        };
        // Not remembered when it failed, so that the next look tries again.
        WATCH.set((if hook.is_invalid() { 0 } else { process }, hook));
    }
}

unsafe extern "system" fn front_resized(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object == OBJID_WINDOW.0 && window == GetForegroundWindow() && fills(window) != FILLS.get() {
        LOOK_NOW.set(true);
    }
}

unsafe fn fills(window: HWND) -> bool {
    let mut info = monitor_info();
    let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
    GetMonitorInfoW(monitor, &mut info).as_bool()
        && frame(window).is_some_and(|f| rules::covered(area(info.rcWork), &[f]))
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

/// When in doubt the answer is no: drawing unseen costs a little, a frozen sky in plain
/// view looks broken.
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
    // Cloaked: on another virtual desktop, or a suspended Store app.
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut _ as *mut c_void,
        size_of::<u32>() as u32,
    );
    // The desktop itself (#32769 is the root window, in front when nothing else is), and
    // see-through parts of Windows that can fill the screen: Start, search and notifications,
    // then Alt+Tab and Task View. A Store app's own top-level window has another class.
    cloaked == 0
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

/// How far down the monitor the top of its taskbar is, from 0 to 1. It is 1 without a
/// taskbar at the bottom, or with one that hides itself.
pub fn ground(monitor: RECT) -> f32 {
    let height = (monitor.bottom - monitor.top).max(1) as f32;
    ((work_area(monitor).bottom - monitor.top) as f32 / height).clamp(0.5, 1.0)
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
        let pace = || Pace::choose(conditions(), false, settings.battery);
        changed();
        assert_eq!(pace(), Pace::Full);
        plug(1);
        assert!(changed(), "every monitor is asked again in the next turn of the loop");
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
