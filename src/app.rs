//! Ties the pieces together: one hidden window for messages, one loop that draws.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::desktop::{self, Layer};
use crate::log;
use crate::render::{Renderer, Surface};
use crate::tray::{self, Tray};

const FRAME: Duration = Duration::from_millis(33);
const CHECK: Duration = Duration::from_secs(2);
const MENU_TIMER: usize = 1;

thread_local! {
    static WALLPAPER: RefCell<Wallpaper> = RefCell::new(Wallpaper::new());
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    // Plain cells, because the window procedure can run in the middle of a tick.
    static REBUILD: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

struct Attached {
    layer: Layer,
    windows: Vec<HWND>,
    surfaces: Vec<Surface>,
}

struct Wallpaper {
    renderer: Option<Renderer>,
    attached: Option<Attached>,
    start: Instant,
    next_check: Instant,
    last_error: String,
}

impl Wallpaper {
    fn new() -> Wallpaper {
        let now = Instant::now();
        Wallpaper {
            renderer: None,
            attached: None,
            start: now,
            next_check: now,
            last_error: String::new(),
        }
    }

    /// One frame, plus whatever upkeep is due. Never fails: problems are logged and retried.
    fn tick(&mut self) {
        let now = Instant::now();
        if REBUILD.take() {
            self.detach();
            self.next_check = now;
        }
        if now >= self.next_check {
            self.next_check = now + CHECK;
            let healthy =
                self.attached.as_ref().is_some_and(|a| a.layer.keep_in_place(&a.windows));
            if !healthy {
                self.detach();
                if let Err(error) = self.attach() {
                    if error != self.last_error {
                        log::write(&format!("not attached, will keep trying: {error}"));
                        self.last_error = error;
                    }
                }
            }
        }
        if let Err(error) = self.draw() {
            log::write(&format!("drawing failed, starting over: {error}"));
            self.detach();
            self.renderer = None;
        }
    }

    fn attach(&mut self) -> std::result::Result<(), String> {
        let layer = Layer::find()?;
        if self.renderer.is_none() {
            let renderer = Renderer::new().map_err(|e| format!("Direct3D: {e}"))?;
            log::write(&format!("graphics: {}", renderer.adapter));
            self.renderer = Some(renderer);
        }
        let renderer = self.renderer.as_ref().unwrap();

        // Stored first, so that a failure halfway still cleans up what was made.
        let attached =
            self.attached.insert(Attached { layer, windows: Vec::new(), surfaces: Vec::new() });
        let result = (|| -> Result<()> {
            for rect in desktop::monitors() {
                let hwnd = layer.create_window(rect)?;
                attached.windows.push(hwnd);
                let size = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
                let surface = renderer.surface(hwnd, size)?;
                // Draw before showing, so there is never an empty flash.
                renderer.draw(&surface, self.start.elapsed().as_secs_f32())?;
                attached.surfaces.push(surface);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                log::write(&format!(
                    "monitor {}x{} at {},{}",
                    size.0, size.1, rect.left, rect.top
                ));
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.detach();
            return Err(format!("window or surface: {error}"));
        }
        log::write(&format!("attached: {layer:?}"));
        self.last_error.clear();
        Ok(())
    }

    fn draw(&self) -> Result<()> {
        if let (Some(renderer), Some(attached)) = (&self.renderer, &self.attached) {
            let time = self.start.elapsed().as_secs_f32();
            for surface in &attached.surfaces {
                renderer.draw(surface, time)?;
            }
        }
        Ok(())
    }

    fn detach(&mut self) {
        if let Some(attached) = self.attached.take() {
            drop(attached.surfaces);
            for hwnd in attached.windows {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            attached.layer.repaint();
        }
    }
}

fn tick() {
    WALLPAPER.with(|w| {
        if let Ok(mut w) = w.try_borrow_mut() {
            w.tick();
        }
    });
}

pub fn run() {
    // A second copy would fight the first over the desktop.
    let _instance = unsafe { CreateMutexW(None, true, w!("Local\\WX-DynamicDesktop")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    log::init();
    log::write(&format!("WX-DynamicDesktop {} on Windows build {}", env!("CARGO_PKG_VERSION"), build()));
    if let Err(error) = start() {
        log::write(&format!("stopped: {error}"));
    }
    TRAY.with(|t| t.take());
    WALLPAPER.with(|w| w.borrow_mut().detach());
    log::write("closed");
}

fn start() -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(layer_proc),
            hInstance: instance,
            lpszClassName: desktop::LAYER_CLASS,
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(control_proc),
            hInstance: instance,
            lpszClassName: w!("WXDynamicDesktop"),
            ..Default::default()
        });
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        // Hidden but top-level: message-only windows do not receive broadcasts.
        let control = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("WXDynamicDesktop"),
            w!("WX-DynamicDesktop"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        let tray = Tray::new(control)?;
        TRAY.with(|t| *t.borrow_mut() = Some(tray));

        let mut next_frame = Instant::now();
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            // Messages can wake the loop early; that must not add frames.
            let now = Instant::now();
            if now >= next_frame {
                next_frame = now + FRAME;
                tick();
            }
            let left = next_frame.saturating_duration_since(Instant::now());
            MsgWaitForMultipleObjectsEx(
                None,
                left.as_millis() as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}

unsafe extern "system" fn control_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        tray::MESSAGE => {
            let event = lp.0 as u32 & 0xFFFF;
            if event == WM_CONTEXTMENU || event == WM_LBUTTONUP {
                // The open menu runs its own message loop; the timer keeps the sky moving.
                SetTimer(Some(hwnd), MENU_TIMER, FRAME.as_millis() as u32, None);
                let chosen = tray::menu(hwnd);
                let _ = KillTimer(Some(hwnd), MENU_TIMER);
                match chosen {
                    tray::QUIT => PostQuitMessage(0),
                    tray::OPEN_LOG => open(&log::path()),
                    _ => {}
                }
            }
        }
        WM_TIMER => tick(),
        WM_DISPLAYCHANGE => {
            log::write("displays changed");
            REBUILD.set(true);
        }
        WM_CLOSE => PostQuitMessage(0),
        WM_ENDSESSION if wp.0 != 0 => PostQuitMessage(0),
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
            log::write("Explorer restarted");
            TRAY.with(|t| {
                if let Ok(t) = t.try_borrow() {
                    if let Some(t) = t.as_ref() {
                        t.show();
                    }
                }
            });
            REBUILD.set(true);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe extern "system" fn layer_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Clicks belong to the desktop.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn open(path: &std::path::Path) {
    let path: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(path.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

fn build() -> u32 {
    use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetVersionExW(&mut info);
    }
    info.dwBuildNumber
}
