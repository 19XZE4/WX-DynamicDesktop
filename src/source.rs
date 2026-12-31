//! The small window for getting the weather from an address of one's own.
//! Owner: see PARTS.md. Built like the one for choosing a city, city.rs.

use std::cell::{Cell, RefCell};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::SS_NOPREFIX;
use windows::Win32::UI::Controls::{EM_LIMITTEXT, EM_SETCUEBANNER, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::compat::GetDpiForWindow;
use crate::live::{self, Source};
use crate::theme;

const CLASS: PCWSTR = w!("WXDynamicDesktopSource");
const CHECKED: u32 = WM_APP + 1;
/// On the control window, like the city window's: only one of them is ever open.
const FRAME_TIMER: usize = 2;
const OK: usize = 1;
const CANCEL: usize = 2;
const EDIT: usize = 10;
const LONGEST: usize = 1000;

const ABOUT: PCWSTR = w!(
    "Use another weather service that works like Open-Meteo or MET Norway, such as a paid plan or your own server. Leave this empty for the standard one."
);

type Checked = std::result::Result<Source, String>;

#[derive(Clone, Copy)]
struct Window {
    main: HWND,
    about: HWND,
    edit: HWND,
    note: HWND,
    ok: HWND,
    font: HFONT,
    back: HBRUSH,
    field: HBRUSH,
    dark: bool,
}

thread_local! {
    static OPEN: Cell<Option<Window>> = const { Cell::new(None) };
    static CHOSEN: RefCell<Option<Source>> = const { RefCell::new(None) };
    // Counts checks, so that the answer to one for an address typed over since is ignored.
    static CHECK: Cell<usize> = const { Cell::new(0) };
}

/// Shows the window and waits for an address that works, or None if the person changes their
/// mind. Everything else on this thread carries on meanwhile, as in [`crate::city::pick`].
pub fn pick(control: HWND, now: &Source) -> Option<Source> {
    if bring_back() {
        return None;
    }
    if let Err(error) = open(now) {
        crate::log::write(&format!("weather source window: {error}"));
        return None;
    }
    unsafe {
        SetTimer(Some(control), FRAME_TIMER, 33, None);
        while let Some(window) = OPEN.get() {
            let mut msg = MSG::default();
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                // Quitting. Hand it on to the main loop.
                let _ = DestroyWindow(window.main);
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            // Gives the window Tab, Enter and Escape.
            if !IsDialogMessageW(window.main, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let _ = KillTimer(Some(control), FRAME_TIMER);
    }
    CHOSEN.take()
}

/// Puts the window in front of the others. False when it is not open.
pub fn bring_back() -> bool {
    let Some(window) = OPEN.get() else { return false };
    unsafe {
        if IsIconic(window.main).as_bool() {
            let _ = ShowWindow(window.main, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window.main);
    }
    true
}

fn open(now: &Source) -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        // Fails harmlessly from the second time on.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // Embedded by build.rs. For the taskbar and Alt+Tab.
            hIcon: LoadIconW(Some(instance), PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let main = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
            CLASS,
            w!("Weather source"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        let child = |class: PCWSTR, text: PCWSTR, style: u32, id: usize| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                text,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                0,
                0,
                0,
                0,
                Some(main),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )
        };
        let typed = HSTRING::from(match now {
            Source::Other(address) => &address[..],
            _ => "",
        });
        let tab = WS_TABSTOP.0;
        let controls = (|| {
            Ok((
                child(w!("STATIC"), ABOUT, SS_NOPREFIX.0, 0)?,
                child(w!("EDIT"), PCWSTR(typed.as_ptr()), tab | WS_BORDER.0 | ES_AUTOHSCROLL as u32, EDIT)?,
                child(w!("STATIC"), w!(""), SS_NOPREFIX.0, 0)?,
                child(w!("BUTTON"), w!("Save"), tab | BS_DEFPUSHBUTTON as u32, OK)?,
            ))
        })();
        let (about, edit, note, ok) = match controls {
            Ok(controls) => controls,
            Err(error) => {
                let _ = DestroyWindow(main);
                return Err(error);
            }
        };

        let dark = theme::dark();
        theme::title_bar(main, dark);
        for control in [edit, ok] {
            theme::control(control, dark);
        }
        let (back, field) = theme::colors(dark);
        OPEN.set(Some(Window {
            main,
            about,
            edit,
            note,
            ok,
            font: HFONT::default(),
            back: CreateSolidBrush(back),
            field: CreateSolidBrush(field),
            dark,
        }));
        theme::center(main, 400, 176);
        lay_out();

        let cue = w!("https://");
        SendMessageW(edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.0 as isize)));
        SendMessageW(edit, EM_LIMITTEXT, Some(WPARAM(LONGEST)), None);
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        let _ = ShowWindow(main, SW_SHOW);
        let _ = SetForegroundWindow(main);
        let _ = SetFocus(Some(edit));
    }
    Ok(())
}

unsafe fn lay_out() {
    let Some(mut window) = OPEN.get() else { return };
    let dpi = GetDpiForWindow(window.main);
    let px = |n: i32| n * dpi as i32 / 96;
    let old = std::mem::replace(&mut window.font, theme::font(dpi));
    OPEN.set(Some(window));

    let mut client = RECT::default();
    let _ = GetClientRect(window.main, &mut client);
    let (margin, button) = (px(16), px(90));
    let width = client.right - 2 * margin;
    let bottom = client.bottom - margin;
    for (control, x, y, w, h) in [
        (window.about, margin, px(12), width, px(50)),
        (window.edit, margin, px(70), width, px(24)),
        (window.note, margin, bottom - px(50), width - button - px(12), px(50)),
        (window.ok, client.right - margin - button, bottom - px(28), button, px(28)),
    ] {
        SendMessageW(control, WM_SETFONT, Some(WPARAM(window.font.0 as usize)), Some(LPARAM(1)));
        let _ = MoveWindow(control, x, y, w, h, true);
    }
    if !old.is_invalid() {
        let _ = DeleteObject(old.into());
    }
}

unsafe fn check(window: &Window) {
    let mut text = [0u16; LONGEST + 1];
    let len = GetWindowTextW(window.edit, &mut text);
    let text = String::from_utf16_lossy(&text[..len.max(0) as usize]);
    let number = CHECK.get() + 1;
    CHECK.set(number);
    say(window, "Checking…");
    // Typing makes it ready again. A button that is switched off can't keep the keyboard.
    let _ = SetFocus(Some(window.edit));
    let _ = EnableWindow(window.ok, false);
    let main = window.main.0 as isize;
    let run = move || {
        let checked: *mut Checked = Box::into_raw(Box::new(live::check(&text)));
        let to = HWND(main as *mut _);
        if PostMessageW(Some(to), CHECKED, WPARAM(number), LPARAM(checked as isize)).is_err() {
            // The window was closed meanwhile.
            drop(Box::from_raw(checked));
        }
    };
    if std::thread::Builder::new().name("source".into()).spawn(run).is_err() {
        ready(window, "Couldn't check that just now. Try again.");
    }
}

unsafe fn ready(window: &Window, note: &str) {
    say(window, note);
    let _ = EnableWindow(window.ok, true);
}

unsafe fn say(window: &Window, note: &str) {
    let _ = SetWindowTextW(window.note, &HSTRING::from(note));
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Not set yet while the window is being created.
    let Some(window) = OPEN.get().filter(|w| w.main == hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_COMMAND => match (wp.0 & 0xFFFF, (wp.0 >> 16) as u32) {
            (EDIT, EN_CHANGE) => {
                // What was checked is no longer what is typed.
                CHECK.set(CHECK.get() + 1);
                ready(&window, "");
            }
            (OK, _) if IsWindowEnabled(window.ok).as_bool() => check(&window),
            (CANCEL, _) => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        },
        // Coming back from another window, Windows gives the keyboard to this one as a whole.
        WM_SETFOCUS => {
            let _ = SetFocus(Some(window.edit));
        }
        CHECKED => {
            let checked = Box::from_raw(lp.0 as *mut Checked);
            if wp.0 == CHECK.get() {
                match *checked {
                    Ok(source) => {
                        CHOSEN.set(Some(source));
                        let _ = DestroyWindow(hwnd);
                    }
                    Err(why) => {
                        ready(&window, &why);
                        let _ = SetFocus(Some(window.edit));
                    }
                }
            }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
            let field = msg == WM_CTLCOLOREDIT;
            theme::text(HDC(wp.0 as *mut _), window.dark, field);
            return LRESULT(if field { window.field } else { window.back }.0 as isize);
        }
        WM_ERASEBKGND => {
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            FillRect(HDC(wp.0 as *mut _), &client, window.back);
            return LRESULT(1);
        }
        WM_DPICHANGED => {
            let to = *(lp.0 as *const RECT);
            let (width, height) = (to.right - to.left, to.bottom - to.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, None, to.left, to.top, width, height, flags);
            lay_out();
        }
        WM_DESTROY => {
            OPEN.set(None);
            CHECK.set(CHECK.get() + 1);
            for object in [window.font.into(), window.back.into(), window.field.into()] {
                let _ = DeleteObject(object);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
