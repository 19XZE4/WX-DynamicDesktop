//! Light or dark, following the person's Windows setting.

use std::ffi::c_void;

use windows::core::{s, w, BOOL, PCSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Controls::SetWindowTheme;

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
