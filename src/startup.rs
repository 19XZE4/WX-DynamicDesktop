//! Start with Windows, through the same per-person registry entry Task Manager lists.

use std::path::Path;

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager and Settings record that an entry has been switched off.
const APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("WX-DynamicDesktop");

pub fn enabled() -> bool {
    command().is_some() && !switched_off()
}

pub fn set(on: bool) -> Result<()> {
    if on {
        let exe = std::env::current_exe()?;
        let command = HSTRING::from(format!("\"{}\"", exe.display()));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(command.as_ptr() as *const _),
                (command.len() as u32 + 1) * 2,
            )
            .ok()?;
        }
    } else {
        delete(RUN)?;
    }
    // Asked for here, so an earlier "off" in Task Manager no longer applies.
    delete(APPROVED)
}

/// If the exe was moved, points the entry at where it is now. A copy that is run while
/// the registered one still exists changes nothing.
pub fn follow_exe() {
    if let Some(command) = command() {
        if !Path::new(command.trim_matches('"')).exists() && !switched_off() {
            let _ = set(true);
        }
    }
}

fn command() -> Option<String> {
    let mut text = [0u16; 1024];
    let mut bytes = size_of_val(&text) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    let len = text.iter().position(|&c| c == 0)?;
    result.is_ok().then(|| String::from_utf16_lossy(&text[..len]))
}

fn switched_off() -> bool {
    let mut data = [0u8; 64];
    let mut bytes = data.len() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            NAME,
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    // The first byte is even for on and odd for off.
    result.is_ok() && data[0] & 1 == 1
}

fn delete(key: PCWSTR) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) } {
        WIN32_ERROR(0) | ERROR_FILE_NOT_FOUND => Ok(()),
        error => error.ok(),
    }
}
