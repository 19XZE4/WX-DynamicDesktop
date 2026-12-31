//! What the weather effects need from the processor. Owner: stage 3.

use crate::state::Conditions;

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // the renderer reads all three
pub enum Format {
    Rgba8,
    /// A quarter of the memory. Bc7 needs feature level 11, which old graphics may lack.
    Bc3,
    Bc7,
}

/// A texture array, bound at t1.
pub struct Texture {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub slices: u32,
    pub mips: u32,
    pub data: Vec<u8>,
    /// Where each level is in `data`: slice 0 from its largest mip to its smallest, then
    /// slice 1, and so on.
    pub levels: Vec<std::ops::Range<usize>>,
}

/// Made by tools/cloudbake.
const CLOUDS: &[u8] = include_bytes!("../assets/clouds.bin");

/// Takes a moment, so the wallpaper calls this away from its loop.
pub fn cloud_texture() -> Texture {
    const HEAD: usize = 16;
    let data = miniz_oxide::inflate::decompress_to_vec(CLOUDS).expect("cloud texture");
    let number = |i: usize| u32::from_le_bytes(data[i * 4..][..4].try_into().unwrap());
    let (width, height, slices, mips) = (number(0), number(1), number(2), number(3));
    let mut levels = Vec::with_capacity((slices * mips) as usize);
    let mut from = HEAD;
    for level in 0..slices * mips {
        let mip = level % mips;
        let blocks = (width >> mip).div_ceil(4) * (height >> mip).div_ceil(4);
        let to = from + blocks as usize * 16;
        levels.push(from..to);
        from = to;
    }
    Texture { format: Format::Bc7, width, height, slices, mips, data, levels }
}

/// Whether clouds() in shaders/weather.hlsl would draw anything at all. When not, the
/// wallpaper skips it. Keep these limits at or below the ones in the shader.
pub fn clouds_showing(w: &Conditions) -> bool {
    [w.cloud_low, w.cloud_mid, w.cloud_high, w.fog].iter().any(|&amount| amount > 0.004)
        || w.rain.max(0.7 * w.snow) > 0.02
        || flashing(w)
}

/// Whether lightning may light the clouds up, which has to be drawn on every frame.
pub fn flashing(w: &Conditions) -> bool {
    w.thunder >= 0.01
}

/// The weather picker in the preview: a name, and what it looks like. The numbers are what
/// the forecast gives in that weather.
pub fn presets() -> Vec<(&'static str, Conditions)> {
    let calm = Conditions { wind_speed: 3.0, wind_from: 270.0, ..Default::default() };
    let sky = |low, mid, high| Conditions { cloud_low: low, cloud_mid: mid, cloud_high: high, ..calm };
    vec![
        ("Clear", calm),
        ("Mostly clear", sky(0.0, 0.05, 0.6)),
        ("Partly cloudy", sky(0.35, 0.1, 0.2)),
        ("Mostly cloudy", sky(0.6, 0.4, 0.3)),
        ("Cloudy", sky(1.0, 0.8, 0.5)),
        ("Windy", Conditions { wind_speed: 14.0, ..sky(0.5, 0.6, 0.4) }),
        ("Fog", Conditions { fog: 0.85, wind_speed: 1.0, ..sky(0.6, 0.0, 0.0) }),
        ("Drizzle", Conditions { rain: 0.1, ..sky(0.9, 0.8, 0.5) }),
        ("Rain", Conditions { rain: 0.5, ..sky(1.0, 0.9, 0.7) }),
        ("Heavy rain", Conditions { rain: 0.95, wind_speed: 7.0, ..sky(1.0, 1.0, 1.0) }),
        ("Thunderstorm", Conditions { rain: 0.8, thunder: 0.7, wind_speed: 8.0, ..sky(1.0, 1.0, 1.0) }),
        ("Light snow", Conditions { snow: 0.3, ..sky(0.9, 0.8, 0.5) }),
        ("Snow", Conditions { snow: 0.6, ..sky(1.0, 0.9, 0.7) }),
        ("Heavy snow", Conditions { snow: 0.95, wind_speed: 7.0, ..sky(1.0, 1.0, 1.0) }),
    ]
}

/// How many particles to draw at this size, each two triangles. 0 skips the pass.
/// shaders/weather.hlsl splits them up the same way: bolt, then rain, then snow.
pub fn particles(weather: &Conditions, size: (u32, u32)) -> u32 {
    let aspect = size.0 as f32 / size.1.max(1) as f32;
    let share = |most: f32, amount: f32| {
        (most * amount.max(0.0).powf(0.7) * aspect / 1.78).ceil() as u32
    };
    let bolt = if weather.thunder > 0.0 { 112 } else { 0 };
    bolt + share(460.0, weather.rain) + share(900.0, weather.snow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cloud_texture_unpacks() {
        let t = cloud_texture();
        assert_eq!(t.levels.len(), (t.slices * t.mips) as usize);
        assert_eq!(t.levels[0].len() as u32, t.width * t.height);
        assert_eq!(t.levels.last().unwrap().end, t.data.len());
    }

    #[test]
    fn only_a_clear_sky_skips_the_clouds() {
        for (name, weather) in presets() {
            assert_eq!(clouds_showing(&weather), name != "Clear", "{name}");
        }
    }

    #[test]
    fn particles_follow_the_weather() {
        let size = (1920, 1080);
        assert_eq!(particles(&Conditions::default(), size), 0);
        let trace = Conditions { rain: 0.05, ..Default::default() };
        let heavy = Conditions { rain: 1.0, ..Default::default() };
        assert!(particles(&trace, size) > 30);
        assert!(particles(&heavy, size) > 5 * particles(&trace, size));
    }
}
