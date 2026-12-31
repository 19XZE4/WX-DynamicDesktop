//! How often each monitor is redrawn, and when not at all. Owner: stage 5.
//! This part watches what Windows is doing; rules.rs makes the decision.
//!
//! State lives in plain cells, because the window procedure can run in the middle of
//! anything else on this thread.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::desktop::{self, class_name};
use crate::rules::{self, Area, Conditions, Pace};
use crate::settings::Settings;
use crate::state::Scene;

/// Window changes that matter usually announce themselves; this catches the rest.
const LOOK: Duration = Duration::from_secs(1);

thread_local! {
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static SWITCHED_AWAY: Cell<bool> = const { Cell::new(false) };
    static DISPLAY_OFF: Cell<bool> = const { Cell::new(false) };
    static ON_BATTERY: Cell<bool> = const { Cell::new(false) };
    static PAUSED: Cell<bool> = const { Cell::new(false) };
    static LOOK_NOW: Cell<bool> = const { Cell::new(true) };
    static NEXT_LOOK: Cell<Option<Instant>> = const { Cell::new(None) };
    static ASK_AGAIN: Cell<bool> = const { Cell::new(false) };
    // Each monitor's current pace by its corner, only to log when it changes.
    static PACES: RefCell<BTreeMap<(i32, i32), Pace>> = const { RefCell::new(BTreeMap::new()) };
    // Only touched in changed() and interval(), which the window procedure never calls
    // while they run.
    static SEEN: RefCell<Seen> = const {
        RefCell::new(Seen { full_screen: false, monitors: Vec::new() })
    };
}

/// What the last look at the windows found.
#[derive(Clone, PartialEq, Default)]
struct Seen {
    full_screen: bool,
    /// Each monitor, and whether windows hide it.
    monitors: Vec<(Area, bool)>,
}

/// Time until this monitor's next frame, or None to pause it. Intervals over two seconds
/// hold the movement still while the light and the weather keep following.
pub fn interval(monitor: RECT, scene: &Scene, settings: &Settings) -> Option<Duration> {
    let covered = SEEN.with_borrow(|seen| {
        seen.monitors.iter().any(|&(place, covered)| place == area(monitor) && covered)
    });
    let pace = Pace::choose(conditions(), covered, settings.battery);
    PACES.with_borrow_mut(|paces| {
        let at = (monitor.left, monitor.top);
        if paces.insert(at, pace) != Some(pace) {
            crate::log::write(&format!("pace at {},{}: {pace:?}", at.0, at.1));
        }
    });
    pace.interval(rules::wanted(scene))
}

/// True when something happened that may change the answers of [`interval`], so every
/// monitor should be asked again now. Called on every turn of the loop.
pub fn changed() -> bool {
    let mut changed = ASK_AGAIN.take();
    let now = Instant::now();
    // Nothing to look at while away: a message ends that.
    if !away() && (LOOK_NOW.take() || NEXT_LOOK.get().is_none_or(|next| now >= next)) {
        NEXT_LOOK.set(Some(now + LOOK));
        let windows = opaque_windows();
        let seen = Seen {
            full_screen: full_screen_app(),
            monitors: desktop::monitors()
                .into_iter()
                .map(|m| (area(m), rules::covered(work_area(m), &windows)))
                .collect(),
        };
        let before = SEEN.replace(seen.clone());
        if before != seen {
            changed = true;
            let hidden = seen.monitors.iter().filter(|m| m.1).count();
            crate::log::write(&format!(
                "covered: {hidden} of {}, full screen: {}",
                seen.monitors.len(),
                seen.full_screen
            ));
        }
    }
    changed
}

/// Not the time for work nobody would miss: a game or film is on, or the screen is off.
pub fn do_not_disturb() -> bool {
    // Nothing is looked at while the PC is locked, so what was in front then does not count.
    DISPLAY_OFF.get() || SWITCHED_AWAY.get() || !away() && SEEN.with_borrow(|seen| seen.full_screen)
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
        away: away(),
        full_screen: SEEN.with_borrow(|seen| seen.full_screen),
        paused: paused(),
        on_battery: ON_BATTERY.get(),
    }
}

/// Registrations last as long as the control window, which is as long as the app.
fn start(control: HWND) {
    unsafe {
        if let Err(error) = WTSRegisterSessionNotification(control, NOTIFY_FOR_THIS_SESSION) {
            crate::log::write(&format!("cannot tell when the PC is locked: {error}"));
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

fn away() -> bool {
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

/// A game in exclusive full screen, or any app in front that fills its whole monitor.
fn full_screen_app() -> bool {
    unsafe {
        let state = SHQueryUserNotificationState();
        if state == Ok(QUNS_RUNNING_D3D_FULL_SCREEN) {
            return true;
        }
        // Not enough by itself: overlays can leave Windows saying "busy" for good.
        let busy = state == Ok(QUNS_BUSY);
        let front = GetForegroundWindow();
        if front.is_invalid() || !hides_what_is_behind(front) {
            return false;
        }
        // Windows doesn't call every borderless game busy. A title bar means it is only
        // maximized, on a desktop whose taskbar hides itself.
        let style = WINDOW_STYLE(GetWindowLongPtrW(front, GWL_STYLE) as u32);
        if !busy && style.contains(WS_CAPTION) {
            return false;
        }
        let mut info = monitor_info();
        let monitor = MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).as_bool()
            && frame(front).is_some_and(|f| rules::covered(area(info.rcMonitor), &[f]))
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
    // The desktop itself (#32769 is the root window, in front when nothing else is), and see-through parts of Windows that can fill the screen: Start,
    // search and notifications, then Alt+Tab and Task View. A Store app's own top-level
    // window has another class.
    cloaked == 0
        && !matches!(
            class_name(hwnd).as_str(),
            "Progman" | "WorkerW" | "#32769" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow"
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
}
