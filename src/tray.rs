//! The tray icon and its menu: the whole user interface. Owner: stage 5.

use std::cell::Cell;

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, DeleteObject, MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::compat::GetSystemMetricsForDpi;
use crate::live::{self, City, Problem, Source};
use crate::settings::{self, Battery, Card, Location, Monitors, Settings};
use crate::{cards, city, lockscreen, pace, source, startup, update};

pub const MESSAGE: u32 = WM_APP + 1;

/// What the app should do after the menu closes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    None,
    /// Settings were changed and saved; the app loads them again.
    SettingsChanged,
    Quit,
}

/// On the control window, where the menu's timer is 1 and the city window's is 2.
const RETRY_TIMER: usize = 3;
const RETRY_MS: u32 = 2000;

thread_local! {
    /// The icon in the tray, or the one the retry timer should add.
    static ICON: Cell<HICON> = const { Cell::new(HICON(std::ptr::null_mut())) };
}

/// Adds the icon, or replaces it if Explorer has it already.
fn add_icon(window: HWND, icon: HICON) -> bool {
    let mut data = data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = MESSAGE;
    data.hIcon = icon;
    for (to, from) in data.szTip.iter_mut().zip("WX-DynamicDesktop".encode_utf16()) {
        *to = from;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    unsafe {
        // Adding fails when the icon is there already, for example because an earlier try
        // timed out but still got through.
        let there = Shell_NotifyIconW(NIM_ADD, &data).as_bool()
            || Shell_NotifyIconW(NIM_MODIFY, &data).as_bool();
        there && Shell_NotifyIconW(NIM_SETVERSION, &data).as_bool()
    }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

unsafe extern "system" fn retry(window: HWND, _: u32, timer: usize, _: u32) {
    let icon = ICON.get();
    if icon.is_invalid() || add_icon(window, icon) {
        let _ = KillTimer(Some(window), timer);
        crate::log::write("tray icon added after all");
    }
}

pub struct Tray {
    window: HWND,
}

impl Tray {
    pub fn new(window: HWND) -> Result<Tray> {
        ICON.set(draw_icon(icon_size())?);
        let tray = Tray { window };
        tray.show();
        Ok(tray)
    }

    /// Also called again when Explorer restarts, because the old icon goes with it. Explorer
    /// says the same when the display scale changes, so the icon is drawn anew at that size.
    pub fn show(&self) {
        if let Ok(icon) = draw_icon(icon_size()) {
            let old = ICON.replace(icon);
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        if !add_icon(self.window, ICON.get()) {
            // Explorer can be too busy just after signing in. Without the icon there would
            // be no way to reach the app, so keep trying.
            crate::log::write("tray icon could not be added yet, will keep trying");
            unsafe {
                SetTimer(Some(self.window), RETRY_TIMER, RETRY_MS, Some(retry));
            }
        }
    }

    /// A short message from Windows beside the icon.
    pub fn say(&self, text: &str) {
        let mut data = data(self.window);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
        for (to, from) in data.szInfoTitle.iter_mut().zip("WX-DynamicDesktop".encode_utf16()) {
            *to = from;
        }
        // One less than there is room for, so that it always ends with a zero.
        let room = data.szInfo.len() - 1;
        for (to, from) in data.szInfo[..room].iter_mut().zip(text.encode_utf16()) {
            *to = from;
        }
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.window), RETRY_TIMER);
            let _ = Shell_NotifyIconW(NIM_DELETE, &data(self.window));
            let _ = DestroyIcon(ICON.take());
        }
    }
}

/// Shows the menu at the pointer and carries out what was picked.
pub fn menu(window: HWND) -> Command {
    let settings = Settings::load();
    let live::Status { problem, rough, .. } = live::status();
    let state = State {
        location_off: problem == Some(Problem::LocationOff),
        location_rough: rough,
        source_silent: matches!(problem, Some(Problem::Offline | Problem::Source)),
        settings: settings.clone(),
        paused: pace::paused(),
        start_with_windows: startup::enabled(),
        update: update::status(),
    };
    let Some(item) = pop_up(window, &state) else { return Command::None };
    match item {
        Item::Quit => return Command::Quit,
        // On its own, so that closing it leaves the wallpaper alone.
        Item::Preview => {
            let started = std::env::current_exe()
                .and_then(|exe| std::process::Command::new(exe).arg("--preview").spawn());
            if let Err(error) = started {
                crate::log::write(&format!("preview not started: {error}"));
            }
        }
        Item::OpenLog => open(&HSTRING::from(crate::log::path().as_path())),
        Item::LocationSettings => open(&HSTRING::from("ms-settings:privacy-location")),
        Item::Pause => pace::set_paused(!state.paused),
        Item::StartWithWindows => {
            if let Err(error) = startup::set(!state.start_with_windows) {
                crate::log::write(&format!("start with Windows not changed: {error}"));
            }
        }
        Item::Automatic => settings::update(|s| s.location = Location::Automatic),
        // Already chosen.
        Item::CurrentCity => {}
        Item::ChooseCity => {
            if let Some(City { name, latitude, longitude }) = city::pick(window) {
                settings::update(|s| s.location = Location::City { name, latitude, longitude });
            }
        }
        Item::SourceStandard => settings::update(|s| s.source = Source::Standard),
        Item::SourceBackup => settings::update(|s| s.source = Source::Backup),
        // Already chosen.
        Item::CurrentSource => {}
        Item::Credit => open(&HSTRING::from(credit(&settings.source).1)),
        Item::ChooseSource => {
            if let Some(source) = source::pick(window, &settings.source) {
                settings::update(|s| s.source = source);
            }
        }
        Item::BatteryFull => settings::update(|s| s.battery = Battery::Full),
        Item::BatterySlower => settings::update(|s| s.battery = Battery::Slower),
        Item::BatteryStill => settings::update(|s| s.battery = Battery::Still),
        Item::MonitorsSpan => settings::update(|s| s.monitors = Monitors::Span),
        Item::MonitorsEach => settings::update(|s| s.monitors = Monitors::Each),
        Item::CardAutomatic => settings::update(|s| s.card = Card::Automatic),
        Item::CardFast => settings::update(|s| s.card = Card::Fast),
        Item::CardSaving => settings::update(|s| s.card = Card::Saving),
        Item::Lightning => settings::update(|s| s.lightning = !s.lightning),
        Item::PauseCovered => settings::update(|s| s.pause_covered = !s.pause_covered),
        Item::Updates => settings::update(|s| s.updates = !s.updates),
        Item::UpdateNow => update::ask(),
        Item::LockScreen => {
            if settings.lock_screen || lockscreen::agreed(window) {
                settings::update(|s| s.lock_screen = !settings.lock_screen);
            }
        }
    }
    if Settings::load() == settings {
        return Command::None;
    }
    pace::ask_again();
    Command::SettingsChanged
}

fn open(what: &HSTRING) {
    unsafe {
        ShellExecuteW(None, w!("open"), what, None, None, SW_SHOWNORMAL);
    }
}

/// Shows the window or question that the menu is still waiting for, if there is one.
pub fn bring_back(window: HWND) {
    if city::bring_back() || source::bring_back() {
        return;
    }
    unsafe {
        let question = GetLastActivePopup(window);
        if question != window {
            let _ = SetForegroundWindow(question);
        }
    }
}

/// Everything the menu shows.
struct State {
    /// Windows refuses to say where the PC is.
    location_off: bool,
    /// It is from the internet address instead.
    location_rough: bool,
    /// The chosen weather source did not answer the last time.
    source_silent: bool,
    settings: Settings,
    paused: bool,
    start_with_windows: bool,
    /// None where updates are not possible, such as in a copy that was not installed.
    update: Option<update::Status>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(usize)]
enum Item {
    Automatic = 1,
    CurrentCity,
    ChooseCity,
    LocationSettings,
    SourceStandard,
    SourceBackup,
    CurrentSource,
    ChooseSource,
    Credit,
    BatteryFull,
    BatterySlower,
    BatteryStill,
    MonitorsSpan,
    MonitorsEach,
    CardAutomatic,
    CardFast,
    CardSaving,
    Lightning,
    Pause,
    PauseCovered,
    LockScreen,
    StartWithWindows,
    Updates,
    UpdateNow,
    Preview,
    OpenLog,
    Quit,
}

const ITEMS: [Item; 27] = {
    use Item::*;
    [
        Automatic,
        CurrentCity,
        ChooseCity,
        LocationSettings,
        SourceStandard,
        SourceBackup,
        CurrentSource,
        ChooseSource,
        Credit,
        BatteryFull,
        BatterySlower,
        BatteryStill,
        MonitorsSpan,
        MonitorsEach,
        CardAutomatic,
        CardFast,
        CardSaving,
        Lightning,
        Pause,
        PauseCovered,
        LockScreen,
        StartWithWindows,
        Updates,
        UpdateNow,
        Preview,
        OpenLog,
        Quit,
    ]
};

/// Shows the menu at the pointer and returns what was chosen, if anything.
fn pop_up(window: HWND, state: &State) -> Option<Item> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        // Destroying the menu destroys the submenus inside it too.
        let chosen = fill(menu, state).map(|()| {
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // Without this the menu does not close when you click elsewhere.
            let _ = SetForegroundWindow(window);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            TrackPopupMenu(menu, flags, at.x, at.y, None, window, None).0 as usize
        });
        let _ = DestroyMenu(menu);
        ITEMS.into_iter().find(|&i| Ok(i as usize) == chosen)
    }
}

/// The letter after each & is its key. Windows acts on a key at once only when no other item
/// in the same menu shares it.
unsafe fn fill(menu: HMENU, state: &State) -> Result<()> {
    let settings = &state.settings;

    let location = submenu(menu, "&Location")?;
    let city = match &settings.location {
        Location::City { name, .. } => Some(name),
        Location::Automatic => None,
    };
    let off = state.location_off && city.is_none();
    let rough = state.location_rough && city.is_none();
    let automatic = if off {
        "&Automatic (off in Windows)"
    } else if rough {
        "&Automatic (nearest town)"
    } else {
        "&Automatic"
    };
    add(location, Item::Automatic, automatic, Mark::radio(city.is_none()))?;
    if let Some(name) = city {
        // A single & would underline the next letter instead of showing.
        add(location, Item::CurrentCity, &name.replace('&', "&&"), Mark::Radio)?;
    }
    add(location, Item::ChooseCity, "&Choose city…", Mark::None)?;
    if off || rough {
        separator(location)?;
        add(location, Item::LocationSettings, "&Turn on location in Windows…", Mark::None)?;
    }

    let weather = submenu(menu, "&Weather source")?;
    let mut sources = vec![
        (Item::SourceStandard, "&Standard".to_string(), settings.source == Source::Standard),
        (Item::SourceBackup, "&Backup (MET Norway)".to_string(), settings.source == Source::Backup),
    ];
    if let Source::Other(_) = settings.source {
        sources.push((Item::CurrentSource, settings.source.name(), true));
    }
    for (item, mut text, chosen) in sources {
        if chosen && state.source_silent {
            text += " (no answer)";
        }
        add(weather, item, &text, Mark::radio(chosen))?;
    }
    add(weather, Item::ChooseSource, "&Other address…", Mark::None)?;
    // Both ask for this where their data is shown.
    separator(weather)?;
    add(weather, Item::Credit, credit(&settings.source).0, Mark::None)?;

    let battery = submenu(menu, "&On battery")?;
    for (item, value, text) in [
        (Item::BatteryStill, Battery::Still, "F&reeze animation"),
        (Item::BatterySlower, Battery::Slower, "S&lower animation"),
        (Item::BatteryFull, Battery::Full, "&Full animation"),
    ] {
        add(battery, item, text, Mark::radio(settings.battery == value))?;
    }

    // With a single monitor there is nothing to choose.
    if GetSystemMetrics(SM_CMONITORS) > 1 {
        let monitors = submenu(menu, "&Monitors")?;
        for (item, value, text) in [
            (Item::MonitorsSpan, Monitors::Span, "&One sky across all"),
            (Item::MonitorsEach, Monitors::Each, "&A sky on each"),
        ] {
            add(monitors, item, text, Mark::radio(settings.monitors == value))?;
        }
    }

    if cards::several() {
        let graphics = submenu(menu, "G&raphics card")?;
        for (item, value, text) in [
            (Item::CardAutomatic, Card::Automatic, "&Automatic (saves power on battery)"),
            (Item::CardFast, Card::Fast, "&Fastest (NVIDIA or AMD)"),
            (Item::CardSaving, Card::Saving, "&Power saving"),
        ] {
            add(graphics, item, text, Mark::radio(settings.card == value))?;
        }
    }

    add(menu, Item::Lightning, "L&ightning flashes", Mark::check(settings.lightning))?;
    add(menu, Item::Pause, "&Pause animation", Mark::check(state.paused))?;
    let covered = Mark::check(settings.pause_covered);
    add(menu, Item::PauseCovered, "Pause &behind maximized windows", covered)?;
    let lock_screen = format!("Show on loc&k screen{}", lockscreen::trouble());
    add(menu, Item::LockScreen, &lock_screen, Mark::check(settings.lock_screen))?;
    separator(menu)?;
    let start = Mark::check(state.start_with_windows);
    add(menu, Item::StartWithWindows, "&Start with Windows", start)?;
    if let Some(status) = &state.update {
        let updates = submenu(menu, "&Updates")?;
        add(updates, Item::Updates, "Install &automatically", Mark::check(settings.updates))?;
        let now = match status {
            update::Status::Idle => "&Check now".into(),
            update::Status::Busy => "&Checking…".into(),
            update::Status::Ready(version) => format!("&Install {version} now"),
        };
        add(updates, Item::UpdateNow, &now, Mark::None)?;
        if *status == update::Status::Busy {
            let _ = EnableMenuItem(updates, Item::UpdateNow as u32, MF_BYCOMMAND | MF_GRAYED);
        }
        separator(updates)?;
        let version = HSTRING::from(format!("This is version {}", env!("WXDD_VERSION")));
        AppendMenuW(updates, MF_STRING | MF_GRAYED, 0, &version)?;
    }
    add(menu, Item::Preview, "Pre&view…", Mark::None)?;
    add(menu, Item::OpenLog, "Open lo&g", Mark::None)?;
    separator(menu)?;
    add(menu, Item::Quit, "&Quit", Mark::None)
}

/// Whose weather it is, and where to read about it.
fn credit(source: &Source) -> (&'static str, &'static str) {
    match source {
        Source::Backup => ("&Weather data from MET Norway", "https://api.met.no/"),
        _ => ("&Weather data by Open-Meteo.com", "https://open-meteo.com/"),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Check,
    Radio,
}

impl Mark {
    fn check(on: bool) -> Mark {
        if on { Mark::Check } else { Mark::None }
    }

    fn radio(on: bool) -> Mark {
        if on { Mark::Radio } else { Mark::None }
    }
}

unsafe fn submenu(menu: HMENU, text: &str) -> Result<HMENU> {
    let sub = CreatePopupMenu()?;
    AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(text))?;
    Ok(sub)
}

unsafe fn separator(menu: HMENU) -> Result<()> {
    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())
}

unsafe fn add(menu: HMENU, item: Item, text: &str, mark: Mark) -> Result<()> {
    let id = item as usize;
    AppendMenuW(menu, MF_STRING, id, &HSTRING::from(text))?;
    match mark {
        Mark::None => {}
        Mark::Check => {
            CheckMenuItem(menu, id as u32, MF_CHECKED.0);
        }
        Mark::Radio => {
            let id = id as u32;
            CheckMenuRadioItem(menu, id, id, id, MF_BYCOMMAND.0)?;
        }
    }
    Ok(())
}

/// The size of tray icons at the main screen's scale as it is now. The plain system metric
/// stays at the scale the app started with.
fn icon_size() -> i32 {
    unsafe {
        let (mut dpi, mut same) = (96, 96);
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetDpiForMonitor(main, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16)
    }
}

/// A sun with a cloud in front of it, drawn at whatever size the tray wants.
fn draw_icon(size: i32) -> Result<HICON> {
    let mut pixels = Vec::with_capacity((size * size) as usize);
    let edge = 0.75 / size as f32;
    let disc = |x: f32, y: f32, cx: f32, cy: f32, r: f32| {
        ((r - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()) / edge + 0.5).clamp(0.0, 1.0)
    };
    for py in 0..size {
        for px in 0..size {
            let (x, y) = ((px as f32 + 0.5) / size as f32, (py as f32 + 0.5) / size as f32);
            let sun = disc(x, y, 0.64, 0.36, 0.26);
            let base = if (0.26..=0.76).contains(&x) && (0.62..=0.88).contains(&y) { 1.0 } else { 0.0 };
            let cloud = disc(x, y, 0.24, 0.70, 0.18)
                .max(disc(x, y, 0.46, 0.58, 0.23))
                .max(disc(x, y, 0.76, 0.71, 0.17))
                .max(base);
            let alpha = sun.max(cloud);
            let channel = |sun_c: f32, cloud_c: f32| {
                ((sun_c * (1.0 - cloud) + cloud_c * cloud) * 255.0) as u32
            };
            let (r, g, b) = (channel(1.0, 0.95), channel(0.78, 0.97), channel(0.20, 1.0));
            pixels.push((((alpha * 255.0) as u32) << 24) | (r << 16) | (g << 8) | b);
        }
    }
    unsafe {
        let mask = vec![0u8; (((size + 15) / 16) * 2 * size) as usize];
        let color = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr() as *const _));
        let mask = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr() as *const _));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every item's text, menu by menu.
    unsafe fn texts(menu: HMENU, out: &mut Vec<Vec<String>>) {
        let mut here = Vec::new();
        for i in 0..GetMenuItemCount(Some(menu)) {
            let mut text = [0u16; 128];
            let len = GetMenuStringW(menu, i as u32, Some(&mut text), MF_BYPOSITION);
            if len > 0 {
                here.push(String::from_utf16_lossy(&text[..len as usize]));
            }
            let sub = GetSubMenu(menu, i);
            if !sub.is_invalid() {
                texts(sub, out);
            }
        }
        out.push(here);
    }

    #[test]
    fn no_two_items_in_a_menu_share_a_key() {
        for trouble in [false, true] {
            let state = State {
                location_off: trouble,
                location_rough: !trouble,
                source_silent: trouble,
                settings: Settings::default(),
                paused: false,
                start_with_windows: false,
                update: Some(if trouble { update::Status::Idle } else { update::Status::Ready("0.1.9".into()) }),
            };
            let mut menus = Vec::new();
            unsafe {
                let menu = CreatePopupMenu().unwrap();
                fill(menu, &state).unwrap();
                texts(menu, &mut menus);
                let _ = DestroyMenu(menu);
            }
            assert!(menus.iter().any(|m| m[0] == "F&reeze animation"));
            for menu in menus {
                let mut keys: Vec<_> =
                    menu.iter().filter_map(|t| Some(t.split_once('&')?.1[..1].to_lowercase())).collect();
                keys.sort();
                let all = keys.len();
                keys.dedup();
                assert_eq!(keys.len(), all, "{menu:?}");
            }
        }
    }
}
