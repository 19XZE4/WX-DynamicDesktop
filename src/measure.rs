//! `--measure`: fills the main monitor with one sky after another for about a minute, at
//! the pace the wallpaper would draw them, and writes down what each one costs. The result
//! opens by itself. Escape or a click stops it early. Owner: the skeleton.

use std::fmt::Write;
use std::time::{Duration, Instant};

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::Alarm;
use crate::render::Renderer;
use crate::sky::scenes;
use crate::state::{self, Conditions, Place, Scene};
use crate::usage::Meter;
use crate::{astro, cards, log, quality, rules, weather};

/// Not counted: loading, and the graphics card changing its speed.
const SETTLE: Duration = Duration::from_millis(1500);
const COUNT: Duration = Duration::from_millis(4500);

/// `quality=1` to `quality=4` measures one of the softer steps in quality.rs.
pub fn run(args: &[String]) {
    let step = args.iter().find_map(|a| a.strip_prefix("quality=")?.parse().ok()).unwrap_or(0);
    let text = report(step).unwrap_or_else(|error| format!("Measuring failed: {error}\r\n"));
    for line in text.lines() {
        log::write(line);
    }
    let path = log::path().with_file_name("measurements.txt");
    if let Err(error) = std::fs::write(&path, text) {
        log::write(&format!("not saved: {error}"));
        return;
    }
    if std::env::var_os("WXDD_TEST").is_none() {
        unsafe {
            ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_path()), None, None, SW_SHOWNORMAL);
        }
    }
}

/// The clear skies come first, because they need no cloud texture in memory.
fn skies() -> Vec<(String, usize, Conditions)> {
    let weather = |name: &str| {
        weather::presets().into_iter().find(|p| p.0 == name).expect("a preset").1
    };
    let mut skies = vec![
        ("Clear day".into(), scenes::MIDDAY, Conditions::default()),
        ("Clear night".into(), scenes::NIGHT, Conditions::default()),
    ];
    for name in ["Partly cloudy", "Cloudy", "Fog", "Rain", "Heavy snow", "Thunderstorm"] {
        skies.push((name.into(), scenes::MIDDAY, weather(name)));
    }
    skies
}

fn report(step: usize) -> Result<String> {
    let launch = Instant::now();
    let (window, size) = window()?;
    let renderer = Renderer::new(crate::settings::Card::Automatic)?;
    renderer.set_quality(step);
    let surface = renderer.surface(window, size)?;
    let alarm = Alarm::new()?;
    let refresh = Duration::from_secs_f32(1.0 / cards::refresh_rate(window));
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    let mut text = format!(
        "WX-DynamicDesktop {} measurements\r\n\r\nGraphics: {}{}\r\nQuality step: {} of 0 (full) to {}\r\nScreen: {} x {}, {:.0} Hz\r\nProcessor threads: {cores}\r\n\r\n",
        env!("WXDD_VERSION"), renderer.adapter,
        if renderer.in_software { " (software, no graphics card)" } else if renderer.integrated { " (part of the processor)" } else { "" },
        renderer.quality_step(), quality::STEPS.len() - 1, size.0, size.1, 1.0 / refresh.as_secs_f32()
    );
    let mut frames = 0u64;
    for (name, scene_shown, conditions) in skies() {
        let mut celestial = astro::celestial(1_782_057_600.0, Place { latitude: 40.0, longitude: -75.0 });
        celestial.scenes = std::array::from_fn(|i| (i == scene_shown) as u8 as f32);
        let wind = state::WIND;
        let start = Instant::now();
        let mut due = start;
        let mut meter = None;
        while start.elapsed() < SETTLE + COUNT {
            if meter.is_none() && start.elapsed() >= SETTLE {
                meter = Some(Meter::new(Some(&renderer), frames));
            }
            let time = start.elapsed().as_secs_f32();
            let scene = Scene {
                time,
                celestial,
                weather: conditions,
                drift: [wind[0] * time, wind[1] * time],
                wind,
                air: crate::state::move_air([0.0; 2], &conditions, time),
                lightning: 1.0,
                by_clock: 1.0,
                struck: -1.0,
                view: Default::default(),
            };
            let every = renderer.quality().refreshes;
            frames += renderer.draw(&surface, &scene, None, every)? as u64;
            if frames == 1 {
                let _ = write!(text, "First picture after {} ms\r\n\r\n", launch.elapsed().as_millis());
            }
            let wait = if renderer.in_software { rules::wanted_at_least(&scene) } else { refresh * every };
            due = (due + wait).max(Instant::now());
            let ready: Vec<HANDLE> = surface.ready().into_iter().collect();
            if !ready.is_empty() && !renderer.in_software {
                due = Instant::now() + Duration::from_millis(100);
            }
            // Messages are dealt with in between, and at least once a frame.
            loop {
                if !messages() {
                    text.push_str("Stopped early.\r\n");
                    return Ok(text);
                }
                let left = due.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                if alarm.wait(left, &ready)?.is_some() {
                    surface.was_asked();
                    break;
                }
            }
        }
        let usage = meter.unwrap_or_else(|| Meter::new(Some(&renderer), frames)).read(Some(&renderer), frames);
        let _ = write!(text, "{name}: {usage}\r\n");
    }
    text.push_str(
        "\r\n\"Graphics\" is the time the graphics card spent on this app's own drawing, at the speed \
         it was running at. It leaves out what Windows does to put the desktop together.\r\n\
         Real use on the desktop, over longer times, is in log.txt next to this file.\r\n",
    );
    unsafe {
        let _ = DestroyWindow(window);
    }
    Ok(text)
}

/// Deals with what is waiting. False once the person wants out.
fn messages() -> bool {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

fn window() -> Result<(HWND, (u32, u32))> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("WXMeasure"),
            ..Default::default()
        });
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut info).ok()?;
        let r = info.rcMonitor;
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        let window = CreateWindowExW(
            Default::default(), w!("WXMeasure"), w!("WX-DynamicDesktop measuring"), WS_POPUP | WS_VISIBLE,
            r.left, r.top, width, height, None, None, Some(instance), None,
        )?;
        let _ = SetForegroundWindow(window);
        Ok((window, (width as u32, height as u32)))
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => PostQuitMessage(0),
        WM_LBUTTONDOWN | WM_CLOSE => PostQuitMessage(0),
        WM_ERASEBKGND => return LRESULT(1),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
