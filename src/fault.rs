//! Makes the graphics fail on purpose, to see that the app copes. Only in builds with
//! `--features faults`; in any other build `check` is nothing. Owner: the skeleton.
//!
//! `WXDD_FAULTS=lost=20+1,clouds=0+9` lets 20 checks of `lost` pass and fails the next one,
//! and fails the first 9 checks of `clouds`. The names are where `check` is called, and in `pace`.

use windows::core::Result;

#[cfg(not(feature = "faults"))]
pub fn check(_: &str) -> Result<()> {
    Ok(())
}

#[cfg(feature = "faults")]
pub fn check(name: &str) -> Result<()> {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use windows::Win32::Foundation::E_OUTOFMEMORY;
    use windows::Win32::Graphics::Dxgi::*;

    static SEEN: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());
    let plan = std::env::var("WXDD_FAULTS").unwrap_or_default();
    let Some(when) = plan.split(',').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')) else {
        return Ok(());
    };
    let (pass, fail) = when.split_once('+').expect("name=pass+fail");
    let (pass, fail): (u32, u32) = (pass.parse().unwrap(), fail.parse().unwrap());
    let mut seen = SEEN.lock().unwrap();
    let count = seen.entry(name.into()).or_default();
    *count += 1;
    if *count <= pass || *count > pass + fail {
        return Ok(());
    }
    crate::log::write(&format!("fault: {name}"));
    Err(match name {
        "crash" => std::process::abort(),
        // One that `guard` catches.
        "trap" => unsafe { std::ptr::null_mut::<u32>().write_volatile(0); unreachable!() },
        "memory" | "clouds" => E_OUTOFMEMORY,
        "busy" => DXGI_ERROR_WAS_STILL_DRAWING,
        _ => DXGI_ERROR_DEVICE_REMOVED,
    }
    .into())
}

/// A stand-in for what tells that a monitor wants its next frame, which Wine lacks: `ticks=0+1`
/// signals 60 times a second, `silent=0+1` never.
#[cfg(feature = "faults")]
pub fn pace() -> Option<windows::core::Owned<windows::Win32::Foundation::HANDLE>> {
    use windows::Win32::System::Threading::*;
    let (ticks, silent) = (check("ticks").is_err(), check("silent").is_err());
    unsafe {
        let timer = CreateWaitableTimerW(None, false, None).ok().map(|t| windows::core::Owned::new(t))?;
        if ticks {
            SetWaitableTimer(*timer, &-1, 16, None, None, false).ok()?;
        }
        (ticks || silent).then_some(timer)
    }
}

#[cfg(not(feature = "faults"))]
pub fn pace() -> Option<windows::core::Owned<windows::Win32::Foundation::HANDLE>> {
    None
}
