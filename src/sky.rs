//! Colours and light of the sky, worked out once per frame so that the shaders stay cheap.
//! Owner: stage 2. Placeholder.

use crate::state::{Celestial, Conditions};

/// The same layout as `SkyLight` in shaders/sky_light.hlsl. A multiple of 16 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Paint {
    /// Brightness of daylight in `x`, the rest is free.
    pub daylight: [f32; 4],
}

pub fn paint(celestial: &Celestial, _weather: &Conditions, _time: f32) -> Paint {
    let t = ((celestial.sun_altitude + 8.0) / 16.0).clamp(0.0, 1.0);
    Paint { daylight: [t * t * (3.0 - 2.0 * t), 0.0, 0.0, 0.0] }
}
