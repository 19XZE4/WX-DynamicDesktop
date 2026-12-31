//! What differs between Windows versions. Owner: the skeleton.
//!
//! Windows refuses to start a program that names a function it does not have, with a message
//! nobody understands. So anything newer than the first Windows 10 is looked up here while
//! running, and never imported directly from the windows crate.

use std::ffi::c_void;

use windows::core::{s, w, Error, Result, BOOL, HSTRING, PCSTR};
use windows::Win32::Foundation::{E_NOTIMPL, HWND, RECT};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Windows 10 version 1607, the first with the functions below. Also Windows 10 LTSB 2016.
const OLDEST: u32 = 14393;

/// The build number of Windows. Asked of its core, because the usual ways answer with an
/// older one while the exe is set to run in a compatibility mode.
pub fn build() -> u32 {
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).unwrap_or_default();
        if let Some(address) = GetProcAddress(ntdll, s!("RtlGetVersion")) {
            type RtlGetVersion = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;
            std::mem::transmute::<_, RtlGetVersion>(address)(&mut info);
        }
    }
    info.dwBuildNumber
}

/// False on a Windows that is too old, after telling the person so.
pub fn supported() -> bool {
    let build = build();
    // 0 is not knowing, which is no reason to refuse.
    if build == 0 || build >= OLDEST {
        return true;
    }
    let text = format!(
        "WX-DynamicDesktop needs Windows 11, or Windows 10 version 1607 or newer.\n\n\
         This PC has an older Windows (build {build}). Windows Update may offer a newer one."
    );
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("WX-DynamicDesktop"), MB_OK | MB_ICONINFORMATION);
    }
    false
}

unsafe fn user32(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    GetProcAddress(GetModuleHandleW(w!("user32.dll")).ok()?, name)
}

// The same names and arguments as in Windows. `supported` keeps the app away from any Windows
// without them, so what they answer there only has to be harmless.

#[allow(non_snake_case)]
pub unsafe fn GetDpiForWindow(window: HWND) -> u32 {
    type Function = unsafe extern "system" fn(HWND) -> u32;
    user32(s!("GetDpiForWindow")).map_or(96, |f| std::mem::transmute::<_, Function>(f)(window))
}

#[allow(non_snake_case)]
pub unsafe fn GetSystemMetricsForDpi(index: SYSTEM_METRICS_INDEX, dpi: u32) -> i32 {
    type Function = unsafe extern "system" fn(i32, u32) -> i32;
    match user32(s!("GetSystemMetricsForDpi")) {
        Some(f) => std::mem::transmute::<_, Function>(f)(index.0, dpi),
        None => GetSystemMetrics(index),
    }
}

#[allow(non_snake_case)]
pub unsafe fn AdjustWindowRectExForDpi(
    rect: &mut RECT,
    style: WINDOW_STYLE,
    menu: bool,
    ex: WINDOW_EX_STYLE,
    dpi: u32,
) -> Result<()> {
    type Function = unsafe extern "system" fn(*mut RECT, u32, BOOL, u32, u32) -> BOOL;
    match user32(s!("AdjustWindowRectExForDpi")) {
        Some(f) => std::mem::transmute::<_, Function>(f)(rect, style.0, menu.into(), ex.0, dpi).ok(),
        None => AdjustWindowRectEx(rect, style, menu, ex),
    }
}

#[allow(non_snake_case)]
pub unsafe fn SystemParametersInfoForDpi(
    action: u32,
    size: u32,
    data: Option<*mut c_void>,
    flags: u32,
    dpi: u32,
) -> Result<()> {
    type Function = unsafe extern "system" fn(u32, u32, *mut c_void, u32, u32) -> BOOL;
    match user32(s!("SystemParametersInfoForDpi")) {
        Some(f) => {
            let data = data.unwrap_or(std::ptr::null_mut());
            std::mem::transmute::<_, Function>(f)(action, size, data, flags, dpi).ok()
        }
        None => Err(Error::from(E_NOTIMPL)),
    }
}
