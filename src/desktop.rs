//! Finds the place between the wallpaper and the desktop icons, and puts windows there.
//!
//! Windows has no documented way to do this. Sending the undocumented message 0x052C to
//! the desktop window ("Progman") makes Explorer split the desktop into layers. What the
//! result looks like depends on the version:
//!
//! Classic (Windows 10, Windows 11 before 24H2): separate top-level windows.
//!     WorkerW
//!       SHELLDLL_DefView      the icons
//!     WorkerW                 <- our windows go inside this one
//!     Progman
//!
//! Raised (Windows 11 24H2 and later): everything is a child of Progman, which has no
//! surface of its own, so our windows must be layered to be shown at all.
//!     Progman
//!       SHELLDLL_DefView      the icons
//!                             <- our windows go here
//!       WorkerW               the wallpaper

use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, MapWindowPoints, RedrawWindow, HDC, HMONITOR, RDW_ALLCHILDREN, RDW_ERASE,
    RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Going from window to window can go round forever when they are restacked meanwhile.
const MOST_WINDOWS: usize = 2000;

pub const LAYER_CLASS: windows::core::PCWSTR = w!("WXDynamicDesktopLayer");

#[derive(Clone, Copy, Debug)]
pub enum Layer {
    Classic { worker: HWND },
    Raised { progman: HWND, icons: HWND },
}

impl Layer {
    pub fn find() -> Result<Layer, String> {
        unsafe {
            let progman = FindWindowW(w!("Progman"), None)
                .map_err(|_| "Explorer's desktop window is not there".to_string())?;
            // Not before the icons are there: an Explorer that is still starting would take
            // the message and have nothing to split off.
            if !has_icons(progman) {
                let mut worker = FindWindowExW(None, None, w!("WorkerW"), None);
                let mut found = false;
                for _ in 0..MOST_WINDOWS {
                    let Ok(top) = worker else { break };
                    found = has_icons(top);
                    if found {
                        break;
                    }
                    worker = FindWindowExW(None, Some(top), w!("WorkerW"), None);
                }
                if !found {
                    return Err("Explorer's icons are not there yet".into());
                }
            }
            // Once with each parameter pair: older builds react to the first, newer to the second.
            for (wp, lp) in [(0, 0), (0xD, 0x1)] {
                SendMessageTimeoutW(
                    progman,
                    0x052C,
                    WPARAM(wp),
                    LPARAM(lp),
                    SMTO_NORMAL | SMTO_ABORTIFHUNG,
                    1000,
                    None,
                );
            }

            let style = GetWindowLongPtrW(progman, GWL_EXSTYLE) as u32;
            if style & WS_EX_NOREDIRECTIONBITMAP.0 != 0 {
                let icons = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None)
                    .map_err(|_| "raised desktop without an icon view".to_string())?;
                return Ok(Layer::Raised { progman, icons });
            }

            let mut worker = HWND::default();
            let _ = EnumWindows(Some(find_worker), LPARAM(&mut worker as *mut HWND as isize));
            if worker.is_invalid() {
                return Err("no wallpaper layer behind the icons".into());
            }
            Ok(Layer::Classic { worker })
        }
    }

    pub fn parent(&self) -> HWND {
        match *self {
            Layer::Classic { worker } => worker,
            Layer::Raised { progman, .. } => progman,
        }
    }

    pub fn is_there(&self) -> bool {
        unsafe { IsWindow(Some(self.parent())).as_bool() }
    }

    /// Creates a hidden window covering `monitor` (screen coordinates) in this layer.
    pub fn create_window(&self, monitor: RECT) -> windows::core::Result<HWND> {
        unsafe {
            let parent = self.parent();
            let place = self.inside(monitor);
            // Otherwise making and removing a window waits for Explorer to hear of it, for
            // as long as it hangs.
            // And never mirrored, as the desktop is in Arabic and Hebrew.
            let quiet = WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY | WS_EX_NOINHERITLAYOUT;
            let ex = match self {
                Layer::Classic { .. } => quiet,
                Layer::Raised { .. } => quiet | WS_EX_LAYERED,
            };
            let hwnd = CreateWindowExW(
                ex,
                LAYER_CLASS,
                None,
                WS_CHILD | WS_CLIPSIBLINGS,
                place.left,
                place.top,
                place.right - place.left,
                place.bottom - place.top,
                Some(parent),
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            if let Layer::Raised { .. } = self {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            }
            self.place(hwnd);
            Ok(hwnd)
        }
    }

    /// Screen coordinates as Explorer's window counts them. Both corners at once, because a
    /// mirrored window counts from the right.
    fn inside(&self, monitor: RECT) -> RECT {
        let mut corners = [
            POINT { x: monitor.left, y: monitor.top },
            POINT { x: monitor.right, y: monitor.bottom },
        ];
        unsafe { MapWindowPoints(None, Some(self.parent()), &mut corners) };
        let [a, b] = corners;
        RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) }
    }

    /// Puts a window back over its monitor after Explorer moved its own, and ours with it.
    pub fn move_back(&self, hwnd: HWND, monitor: RECT) {
        let place = self.inside(monitor);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                place.left,
                place.top,
                place.right - place.left,
                place.bottom - place.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn place(&self, hwnd: HWND) {
        let after = match *self {
            Layer::Classic { .. } => HWND_TOP,
            Layer::Raised { icons, .. } => icons,
        };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Explorer can restack or rebuild its windows at any time, for example when the
    /// wallpaper is changed. Puts ours back in order; false means they are gone.
    pub fn keep_in_place(&self, windows: &[HWND]) -> bool {
        unsafe {
            if !windows.iter().all(|&w| IsWindow(Some(w)).as_bool()) {
                return false;
            }
            let Layer::Raised { icons, .. } = *self else { return true };
            if !IsWindow(Some(icons)).as_bool() {
                return false;
            }
            for &hwnd in windows {
                if !self.is_between(hwnd, icons) {
                    crate::log::write("window order changed, putting it back");
                    self.place(hwnd);
                }
            }
            true
        }
    }

    /// Icons somewhere above `hwnd`, and no wallpaper window above it.
    unsafe fn is_between(&self, hwnd: HWND, icons: HWND) -> bool {
        let mut above = GetWindow(hwnd, GW_HWNDPREV);
        for _ in 0..MOST_WINDOWS {
            let Ok(w) = above else { break };
            if w == icons {
                return true;
            }
            if class_name(w) == "WorkerW" {
                return false;
            }
            above = GetWindow(w, GW_HWNDPREV);
        }
        false
    }

    /// Has Explorer repaint the wallpaper we were covering. Deliberately not
    /// SPI_SETDESKWALLPAPER, which would touch the person's own wallpaper setting.
    pub fn repaint(&self) {
        unsafe {
            let _ = RedrawWindow(
                Some(self.parent()),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
}

unsafe fn has_icons(top: HWND) -> bool {
    FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None).is_ok()
}

unsafe extern "system" fn find_worker(top: HWND, out: LPARAM) -> BOOL {
    if has_icons(top) {
        // The wallpaper layer is the next WorkerW below the window that holds the icons.
        if let Ok(worker) = FindWindowExW(None, Some(top), w!("WorkerW"), None) {
            *(out.0 as *mut HWND) = worker;
            return false.into();
        }
    }
    true.into()
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Where a window is on the screen.
pub fn place_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    Some(rect)
}

/// From left to right. None for the moment when there are none, such as while docking.
pub fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, rect: *mut RECT, out: LPARAM) -> BOOL {
        let (list, rect) = (&mut *(out.0 as *mut Vec<RECT>), *rect);
        // Some remote control programs add a monitor that is empty or a copy of another.
        if rect.right > rect.left && rect.bottom > rect.top && !list.contains(&rect) {
            list.push(rect);
        }
        true.into()
    }
    let mut list: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| (m.left, m.top, m.right, m.bottom));
    list
}
