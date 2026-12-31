//! How often each monitor is redrawn, and when not at all. Owner: stage 5.
//! Placeholder: 30 frames a second, always.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};

use crate::settings::Settings;
use crate::state::Scene;

/// Time until this monitor's next frame, or None to pause it. Asked again after every
/// frame, and about once a second while paused, so it has to be cheap. Intervals over two
/// seconds hold the movement still while the light and the weather keep following.
pub fn interval(_monitor: RECT, _scene: &Scene, _settings: &Settings) -> Option<Duration> {
    Some(Duration::from_millis(33))
}

/// Sees every message the hidden control window gets, starting with WM_CREATE, which is the
/// time to register for lock, display and power news. Can run in the middle of a frame.
pub fn on_message(_control: HWND, _msg: u32, _wp: WPARAM, _lp: LPARAM) {}
