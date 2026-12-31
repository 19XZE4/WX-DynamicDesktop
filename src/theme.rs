//! Light or dark, following the person's Windows setting.

use std::ffi::c_void;

use windows::core::{s, w, BOOL, PCSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::compat::{AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi};

/// Lets menus go dark with the rest of Windows. There is no documented way: these two
/// functions have only numbers, unchanged since Windows 10 1903. Without them the menu
/// is simply light.
pub fn init(windows_build: u32) {
    if windows_build < 18362 {
        return;
    }
    unsafe {
        let Ok(uxtheme) = LoadLibraryA(s!("uxtheme.dll")) else { return };
        if let Some(set_preferred_app_mode) = GetProcAddress(uxtheme, PCSTR(135 as *const u8)) {
            let set: unsafe extern "system" fn(i32) -> i32 =
                std::mem::transmute(set_preferred_app_mode);
            set(1); // 1: follow the system.
        }
        if let Some(flush_menu_themes) = GetProcAddress(uxtheme, PCSTR(136 as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush_menu_themes);
            flush();
        }
    }
}

pub fn dark() -> bool {
    let mut light = 1u32;
    let mut bytes = size_of::<u32>() as u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut _ as *mut c_void),
            Some(&mut bytes),
        );
    }
    light == 0
}

pub fn title_bar(window: HWND, dark: bool) {
    let value = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const _ as *const c_void,
            size_of::<BOOL>() as u32,
        );
    }
}

pub fn control(control: HWND, dark: bool) {
    unsafe {
        let name = if dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
        let _ = SetWindowTheme(control, name, None);
    }
}

/// Drop-down lists go dark under a name of their own.
pub fn drop_down(control: HWND, dark: bool) {
    unsafe {
        let name = if dark { w!("DarkMode_CFD") } else { w!("Explorer") };
        let _ = SetWindowTheme(control, name, None);
    }
}

/// Behind a window, and behind its text boxes and lists.
pub fn colors(dark: bool) -> (COLORREF, COLORREF) {
    let (back, field) = if dark { (0x202020, 0x2B2B2B) } else { (0xF3F3F3, 0xFFFFFF) };
    (COLORREF(back), COLORREF(field))
}

/// Text on one of those two.
pub fn text(dc: HDC, dark: bool, field: bool) {
    let colors = colors(dark);
    unsafe {
        SetTextColor(dc, COLORREF(if dark { 0xFFFFFF } else { 0x1A1A1A }));
        SetBkMode(dc, TRANSPARENT);
        // A list fills its rows with this color, not with the brush.
        SetBkColor(dc, if field { colors.1 } else { colors.0 });
    }
}

/// The font Windows uses in its own messages. The caller deletes it.
pub fn font(dpi: u32) -> HFONT {
    let mut metrics =
        NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    unsafe {
        let _ = SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some(&mut metrics as *mut _ as *mut _),
            0,
            dpi,
        );
        CreateFontIndirectW(&metrics.lfMessageFont)
    }
}

/// Puts a window with this much room inside, given for a scale of 100%, in the middle of the
/// screen the pointer is on, at that screen's scale.
pub fn center(window: HWND, width: i32, height: i32) {
    unsafe {
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        // Moving there first gives the window that monitor's DPI.
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(window, None, work.left, work.top, 0, 0, SWP_NOSIZE | flags);
        let dpi = GetDpiForWindow(window) as i32;
        let mut frame = RECT { left: 0, top: 0, right: width * dpi / 96, bottom: height * dpi / 96 };
        let style = WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let _ = AdjustWindowRectExForDpi(&mut frame, style, false, ex, dpi as u32);
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let (left, top) = ((work.left + work.right - width) / 2, (work.top + work.bottom - height) / 2);
        let _ = SetWindowPos(window, None, left, top, width, height, flags);
    }
}
