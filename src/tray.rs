//! The tray icon and its menu: the whole user interface. Owner: stage 5.

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MESSAGE: u32 = WM_APP + 1;
const QUIT: usize = 1;
const OPEN_LOG: usize = 2;

/// What the app should do after the menu closes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    None,
    /// Settings were changed and saved; the app loads them again.
    #[allow(dead_code)] // until there are settings
    SettingsChanged,
    Quit,
}

pub struct Tray {
    window: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(window: HWND) -> Result<Tray> {
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let tray = Tray { window, icon: draw_icon(size)? };
        tray.show();
        Ok(tray)
    }

    /// Also called again when Explorer restarts, because the old icon goes with it.
    pub fn show(&self) {
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = MESSAGE;
        data.hIcon = self.icon;
        for (to, from) in data.szTip.iter_mut().zip("WX-DynamicDesktop".encode_utf16()) {
            *to = from;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                crate::log::write("tray icon could not be added yet");
            }
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            ..Default::default()
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// Shows the menu at the pointer and carries out what was picked.
pub fn menu(window: HWND) -> Command {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return Command::None };
        let _ = AppendMenuW(menu, MF_STRING, OPEN_LOG, w!("Open log"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu does not close when you click elsewhere.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        let _ = DestroyMenu(menu);
        match chosen.0 as usize {
            QUIT => Command::Quit,
            OPEN_LOG => {
                open(&crate::log::path());
                Command::None
            }
            _ => Command::None,
        }
    }
}

fn open(path: &std::path::Path) {
    let path: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(path.as_ptr()), None, None, SW_SHOWNORMAL);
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
