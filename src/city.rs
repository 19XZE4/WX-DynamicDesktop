//! The small window for choosing a city by name. Owner: stage 5.

use std::cell::{Cell, RefCell};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::SS_NOPREFIX;
use windows::Win32::UI::Controls::EM_SETCUEBANNER;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::compat::{AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi};
use crate::theme;
use crate::live::{self, City};

const CLASS: PCWSTR = w!("WXDynamicDesktopCity");
const FOUND: u32 = WM_APP + 1;
const TYPING_TIMER: usize = 1;
/// On the control window, where the menu's own timer is 1.
const FRAME_TIMER: usize = 2;
/// How long typing must rest before a search goes out.
const TYPING_MS: u32 = 300;
const OK: usize = 1;
const CANCEL: usize = 2;
const EDIT: usize = 10;
const LIST: usize = 11;

type Found = std::result::Result<Vec<City>, String>;

#[derive(Clone, Copy)]
struct Window {
    main: HWND,
    edit: HWND,
    list: HWND,
    note: HWND,
    ok: HWND,
    font: HFONT,
    back: HBRUSH,
    field: HBRUSH,
    dark: bool,
}

thread_local! {
    static OPEN: Cell<Option<Window>> = const { Cell::new(None) };
    static PLACES: RefCell<Vec<City>> = const { RefCell::new(Vec::new()) };
    static CHOSEN: RefCell<Option<City>> = const { RefCell::new(None) };
    // Counts searches, so that a slow answer to an old one is ignored.
    static SEARCH: Cell<usize> = const { Cell::new(0) };
}

/// Shows the window and waits for a city to be picked, or None if the person changes their
/// mind. Everything else on this thread carries on meanwhile: `control` gets a timer
/// message for each frame, like it does while the menu is open.
pub fn pick(control: HWND) -> Option<City> {
    if bring_back() {
        return None;
    }
    if let Err(error) = open() {
        crate::log::write(&format!("city window: {error}"));
        return None;
    }
    unsafe {
        SetTimer(Some(control), FRAME_TIMER, 33, None);
        while OPEN.get().is_some() {
            let mut msg = MSG::default();
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                // Quitting. Hand it on to the main loop.
                close();
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if !handles(&msg) {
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

fn open() -> Result<()> {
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
            w!("Choose city"),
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
        let tab = WS_TABSTOP.0;
        let list_style = tab
            | WS_BORDER.0
            | WS_VSCROLL.0
            | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32;
        let controls = (|| {
            Ok((
                child(w!("EDIT"), w!(""), tab | WS_BORDER.0 | ES_AUTOHSCROLL as u32, EDIT)?,
                child(w!("LISTBOX"), w!(""), list_style, LIST)?,
                child(w!("STATIC"), w!(""), SS_NOPREFIX.0, 0)?,
                child(w!("BUTTON"), w!("Use this city"), tab | BS_DEFPUSHBUTTON as u32, OK)?,
            ))
        })();
        let (edit, list, note, ok) = match controls {
            Ok(controls) => controls,
            Err(error) => {
                let _ = DestroyWindow(main);
                return Err(error);
            }
        };

        let dark = theme::dark();
        theme::title_bar(main, dark);
        for control in [edit, list, ok] {
            theme::control(control, dark);
        }
        let (back, field) = colors(dark);
        OPEN.set(Some(Window {
            main,
            edit,
            list,
            note,
            ok,
            font: HFONT::default(),
            back: CreateSolidBrush(back),
            field: CreateSolidBrush(field),
            dark,
        }));

        // In the middle of the screen the pointer is on, at that screen's scale.
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        // Moving there first gives the window that monitor's DPI.
        let _ = SetWindowPos(
            main,
            None,
            work.left,
            work.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let dpi = GetDpiForWindow(main) as i32;
        let mut frame = RECT { left: 0, top: 0, right: 380 * dpi / 96, bottom: 300 * dpi / 96 };
        let style = WINDOW_STYLE(GetWindowLongPtrW(main, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(main, GWL_EXSTYLE) as u32);
        let _ = AdjustWindowRectExForDpi(&mut frame, style, false, ex, dpi as u32);
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let _ = SetWindowPos(
            main,
            None,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        lay_out();

        let cue = w!("Search for a city");
        SendMessageW(edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.0 as isize)));
        let _ = EnableWindow(ok, false);
        let _ = ShowWindow(main, SW_SHOW);
        let _ = SetForegroundWindow(main);
        let _ = SetFocus(Some(edit));
    }
    Ok(())
}

/// Behind the window, and behind the text box and the list.
fn colors(dark: bool) -> (COLORREF, COLORREF) {
    let (back, field) = if dark { (0x202020, 0x2B2B2B) } else { (0xF3F3F3, 0xFFFFFF) };
    (COLORREF(back), COLORREF(field))
}

fn close() {
    if let Some(window) = OPEN.get() {
        unsafe {
            let _ = DestroyWindow(window.main);
        }
    }
}

/// Gives the window its keyboard behavior: Tab, Enter, Escape, and the arrow keys moving
/// through the list while typing.
fn handles(msg: &MSG) -> bool {
    let Some(window) = OPEN.get() else { return false };
    unsafe {
        let arrow = matches!(VIRTUAL_KEY(msg.wParam.0 as u16), VK_UP | VK_DOWN);
        if msg.message == WM_KEYDOWN && msg.hwnd == window.edit && arrow {
            SendMessageW(window.list, WM_KEYDOWN, Some(msg.wParam), Some(msg.lParam));
            return true;
        }
        IsDialogMessageW(window.main, msg).as_bool()
    }
}

unsafe fn lay_out() {
    let Some(mut window) = OPEN.get() else { return };
    let dpi = GetDpiForWindow(window.main);
    let px = |n: i32| n * dpi as i32 / 96;

    let mut metrics =
        NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    let _ = SystemParametersInfoForDpi(
        SPI_GETNONCLIENTMETRICS.0,
        metrics.cbSize,
        Some(&mut metrics as *mut _ as *mut _),
        0,
        dpi,
    );
    let old = std::mem::replace(&mut window.font, CreateFontIndirectW(&metrics.lfMessageFont));
    OPEN.set(Some(window));

    let mut client = RECT::default();
    let _ = GetClientRect(window.main, &mut client);
    let (margin, gap, row, button) = (px(16), px(10), px(24), px(110));
    let width = client.right - 2 * margin;
    let bottom = client.bottom - margin - px(28);
    // The one about the internet connection takes two lines.
    let two_lines = GetWindowTextLengthW(window.note) > 35;
    let (note_top, note_height) = if two_lines { (-px(2), px(34)) } else { (px(6), px(20)) };
    let list_top = margin + row + gap;
    for (control, x, y, w, h) in [
        (window.edit, margin, margin, width, row),
        (window.list, margin, list_top, width, bottom - gap - list_top),
        (window.note, margin, bottom + note_top, width - button - gap, note_height),
        (window.ok, client.right - margin - button, bottom, button, px(28)),
    ] {
        SendMessageW(control, WM_SETFONT, Some(WPARAM(window.font.0 as usize)), Some(LPARAM(1)));
        let _ = MoveWindow(control, x, y, w, h, true);
    }
    if !old.is_invalid() {
        let _ = DeleteObject(old.into());
    }
}

unsafe fn search(window: &Window) {
    let mut text = [0u16; 128];
    let len = GetWindowTextW(window.edit, &mut text);
    let text = String::from_utf16_lossy(&text[..len.max(0) as usize]).trim().to_string();
    let number = SEARCH.get() + 1;
    SEARCH.set(number);
    if text.is_empty() {
        show(window, Ok(Vec::new()), "");
        return;
    }
    say(window, "Searching…");
    let main = window.main.0 as isize;
    std::thread::spawn(move || {
        let found: *mut Found = Box::into_raw(Box::new(live::search(&text)));
        let to = HWND(main as *mut _);
        if PostMessageW(Some(to), FOUND, WPARAM(number), LPARAM(found as isize)).is_err() {
            // The window was closed meanwhile.
            drop(Box::from_raw(found));
        }
    });
}

unsafe fn show(window: &Window, found: Found, when_empty: &str) {
    let (places, note) = match found {
        Ok(places) if places.is_empty() => (places, when_empty.to_string()),
        Ok(places) => (places, String::new()),
        Err(error) => (Vec::new(), error),
    };
    SendMessageW(window.list, LB_RESETCONTENT, None, None);
    for place in &places {
        let name = HSTRING::from(&place.name);
        SendMessageW(window.list, LB_ADDSTRING, None, Some(LPARAM(name.as_ptr() as isize)));
    }
    // The best match is ready for Enter.
    SendMessageW(window.list, LB_SETCURSEL, Some(WPARAM(0)), None);
    let _ = EnableWindow(window.ok, !places.is_empty());
    say(window, &note);
    PLACES.set(places);
}

unsafe fn say(window: &Window, note: &str) {
    let _ = SetWindowTextW(window.note, &HSTRING::from(note));
    // Some notes take more room than others.
    lay_out();
}

unsafe fn choose(window: &Window) {
    let index = SendMessageW(window.list, LB_GETCURSEL, None, None).0;
    let place = PLACES.with_borrow(|p| usize::try_from(index).ok().and_then(|i| p.get(i).cloned()));
    if let Some(place) = place {
        CHOSEN.set(Some(place));
        let _ = DestroyWindow(window.main);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Not set yet while the window is being created.
    let Some(window) = OPEN.get().filter(|w| w.main == hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_COMMAND => match (wp.0 & 0xFFFF, (wp.0 >> 16) as u32) {
            (EDIT, EN_CHANGE) => {
                // What is listed no longer answers what is typed.
                let _ = EnableWindow(window.ok, false);
                SetTimer(Some(hwnd), TYPING_TIMER, TYPING_MS, None);
            }
            (LIST, LBN_DBLCLK) => choose(&window),
            (OK, _) if IsWindowEnabled(window.ok).as_bool() => choose(&window),
            (CANCEL, _) => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        },
        WM_TIMER if wp.0 == TYPING_TIMER => {
            let _ = KillTimer(Some(hwnd), TYPING_TIMER);
            search(&window);
        }
        // Coming back from another window, Windows gives the keyboard to this one as a whole.
        WM_SETFOCUS => {
            let _ = SetFocus(Some(window.edit));
        }
        FOUND => {
            let found = Box::from_raw(lp.0 as *mut Found);
            if wp.0 == SEARCH.get() {
                show(&window, *found, "No city by that name");
            }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            let dc = HDC(wp.0 as *mut _);
            SetTextColor(dc, COLORREF(if window.dark { 0xFFFFFF } else { 0x1A1A1A }));
            SetBkMode(dc, TRANSPARENT);
            let (back, field) = colors(window.dark);
            let (color, brush) = match msg {
                WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => (field, window.field),
                _ => (back, window.back),
            };
            // A list fills its rows with this color, not with the brush.
            SetBkColor(dc, color);
            return LRESULT(brush.0 as isize);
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
            SEARCH.set(SEARCH.get() + 1);
            PLACES.take();
            for object in [window.font.into(), window.back.into(), window.field.into()] {
                let _ = DeleteObject(object);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
