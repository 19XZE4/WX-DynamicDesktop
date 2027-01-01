//! Which graphics card draws the sky, and what the screens can show. Owner: the skeleton.

use std::cell::RefCell;

use windows::core::Interface;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;

pub use crate::settings::Card;

/// The maker of the software renderer, among the makers of graphics cards.
pub const MICROSOFT: u32 = 0x1414;

/// What is asked for again and again, kept because looking for cards can wake a laptop's second one.
struct Known {
    factory: IDXGIFactory1,
    several: Option<bool>,
}

thread_local!(static KNOWN: RefCell<Option<Known>> = const { RefCell::new(None) });

/// Anew only after cards or screens have come, gone or changed, HDR included.
fn known<T>(ask: impl FnOnce(&mut Known) -> T) -> Option<T> {
    KNOWN.with_borrow_mut(|known| unsafe {
        known.take_if(|k| !k.factory.IsCurrent().as_bool());
        if known.is_none() {
            *known = CreateDXGIFactory1().ok().map(|factory| Known { factory, several: None });
        }
        known.as_mut().map(ask)
    })
}

/// The cards in this PC, the fastest first or the most frugal. Laptops often have two: one that is
/// part of the processor, which Windows picks when not asked, and one from NVIDIA or AMD.
fn all(card: Card) -> Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)> {
    let mut cards = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return cards };
        // Windows 10 before version 1803 has no opinion, so the one with more memory counts as faster.
        let ranked = factory.cast::<IDXGIFactory6>().ok();
        let preference = match card {
            Card::Saving => DXGI_GPU_PREFERENCE_MINIMUM_POWER,
            _ => DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
        };
        for i in 0..16 {
            let Ok(found) = (match &ranked {
                Some(factory) => factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, preference),
                None => factory.EnumAdapters1(i),
            }) else {
                break;
            };
            let Ok(desc) = found.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 && desc.VendorId != MICROSOFT {
                cards.push((found, desc));
            }
        }
        if ranked.is_none() {
            cards.sort_by_key(|(_, desc)| std::cmp::Reverse(desc.DedicatedVideoMemory));
            if card == Card::Saving {
                cards.reverse();
            }
        }
    }
    cards
}

/// The card to draw on, or None to leave it to Windows because there is no choice.
pub fn find(card: Card) -> Option<IDXGIAdapter1> {
    let cards = all(card);
    if cards.len() < 2 {
        return None;
    }
    let name = |desc: &DXGI_ADAPTER_DESC1| {
        String::from_utf16_lossy(desc.Description.split(|&c| c == 0).next().unwrap_or_default())
    };
    let names: Vec<_> = cards.iter().map(|(_, desc)| name(desc)).collect();
    crate::log::write(&format!("graphics cards, {card:?} first: {}", names.join(", ")));
    cards.into_iter().next().map(|(card, _)| card)
}

/// Whether there is a card to choose.
pub fn several() -> bool {
    known(|k| *k.several.get_or_insert_with(|| all(Card::Fast).len() > 1)).unwrap_or(false)
}

/// How bright to draw white in plain amounts of light, where 1 is 80 candela a square metre. 0 for an
/// ordinary screen, which takes 8 bits a colour: Windows would only round for us.
pub fn white(window: HWND) -> f32 {
    deep(window).unwrap_or(0.0)
}

fn deep(window: HWND) -> Option<f32> {
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let factory = known(|k| k.factory.clone())?;
        for i in 0..16 {
            let Ok(card) = factory.EnumAdapters1(i) else { break };
            for o in 0..16 {
                let Ok(output) = card.EnumOutputs(o) else { break };
                let Some(desc) = output.cast::<IDXGIOutput6>().ok().and_then(|o| o.GetDesc1().ok()) else { continue };
                if desc.Monitor != monitor {
                    continue;
                }
                if desc.BitsPerColor <= 8 {
                    return None;
                }
                // Only in HDR does white have a brightness of its own, set by a slider in Windows. Without
                // knowing it the sky would be too dark, so then it stays with 8 bits.
                let hdr = desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                return if hdr { white_level(&desc.DeviceName) } else { Some(1.0) };
            }
        }
    }
    None
}

/// Where Windows has white on an HDR screen, by the name of that screen.
unsafe fn white_level(screen: &[u16; 32]) -> Option<f32> {
    let (mut paths, mut modes) = (0, 0);
    GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).ok().ok()?;
    let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    let (to, from) = (path.as_mut_ptr(), mode.as_mut_ptr());
    QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, to, &mut modes, from, None).ok().ok()?;
    for path in &path[..paths as usize] {
        let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        name.header.size = size_of_val(&name) as u32;
        name.header.adapterId = path.sourceInfo.adapterId;
        name.header.id = path.sourceInfo.id;
        if DisplayConfigGetDeviceInfo(&mut name.header) != 0 || name.viewGdiDeviceName != *screen {
            continue;
        }
        let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
        white.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
        white.header.size = size_of_val(&white) as u32;
        white.header.adapterId = path.targetInfo.adapterId;
        white.header.id = path.targetInfo.id;
        let known = DisplayConfigGetDeviceInfo(&mut white.header) == 0 && white.SDRWhiteLevel > 0;
        return known.then(|| white.SDRWhiteLevel as f32 / 1000.0);
    }
    None
}

/// How often the screen behind a window takes a new picture, per second.
pub fn refresh_rate(window: HWND) -> f32 {
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let name = windows::core::PCWSTR(info.szDevice.as_ptr());
        let known = GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO).as_bool()
            && EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode).as_bool();
        // 0 and 1 stand for "whatever the screen does".
        if known && mode.dmDisplayFrequency > 1 { (mode.dmDisplayFrequency as f32).clamp(20.0, 500.0) } else { 60.0 }
    }
}
