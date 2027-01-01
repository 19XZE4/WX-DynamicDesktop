//! What the clouds need from the processor, and the weather picker. Owner: see PARTS.md.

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

/// Takes a moment, so the wallpaper calls this away from its loop. None if it is damaged: the
/// sky must go on without clouds then.
pub fn cloud_texture() -> Option<Texture> {
    unpack(CLOUDS)
}

fn unpack(packed: &[u8]) -> Option<Texture> {
    const HEAD: usize = 16;
    /// Far more than it takes, so that damage cannot ask for all the memory there is.
    const MOST: usize = 64 << 20;
    let data = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, MOST).ok()?;
    let number = |i: usize| Some(u32::from_le_bytes(data.get(i * 4..i * 4 + 4)?.try_into().ok()?));
    let (width, height, slices, mips) = (number(0)?, number(1)?, number(2)?, number(3)?);
    let sizes = [width, height].iter().all(|side| (4..=16384).contains(side) && side % 4 == 0);
    if !sizes || !(1..=64).contains(&slices) || !(1..=width.max(height).ilog2() + 1).contains(&mips) {
        return None;
    }
    let mut levels = Vec::with_capacity((slices * mips) as usize);
    let mut from = HEAD;
    for level in 0..slices * mips {
        let mip = level % mips;
        let blocks = (width >> mip).max(1).div_ceil(4) * (height >> mip).max(1).div_ceil(4);
        let to = from + blocks as usize * 16;
        levels.push(from..to);
        from = to;
    }
    (from == data.len()).then_some(Texture { format: Format::Bc7, width, height, slices, mips, data, levels })
}

/// How much fog, haze, smoke and dust there is together, as shaders/fog.hlsl adds them up.
/// It draws nothing up to `AIR_NONE`, and hides everything behind it from `AIR_FULL`.
pub fn air(w: &Conditions) -> f32 {
    w.fog + w.haze + w.smoke + w.dust
}
pub const AIR_NONE: f32 = 0.004;
pub const AIR_FULL: f32 = 0.75;

/// Whether clouds() in shaders/weather.hlsl would draw anything that can be seen. When not, the
/// wallpaper skips it. Keep this limit at or below the ones in the shader.
pub fn clouds_showing(w: &Conditions) -> bool {
    air(w) < AIR_FULL && [w.cloud_low, w.cloud_mid, w.cloud_high].iter().any(|&amount| amount > 0.004)
}

/// The same for soft() there: fog and its like, and the curtains of rain and shafts of light below the clouds.
pub fn soft_showing(w: &Conditions) -> bool {
    air(w) > AIR_NONE || w.rain.max(0.7 * w.snow) > 0.02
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
        ("Haze", Conditions { haze: 0.85, wind_speed: 1.0, ..calm }),
        ("Smoke", Conditions { smoke: 0.85, wind_speed: 1.0, ..calm }),
        ("Dust", Conditions { dust: 0.85, wind_speed: 8.0, ..calm }),
        ("Drizzle", Conditions { rain: 0.1, ..sky(0.9, 0.8, 0.5) }),
        ("Rain", Conditions { rain: 0.5, ..sky(1.0, 0.9, 0.7) }),
        ("Heavy rain", Conditions { rain: 0.95, wind_speed: 7.0, ..sky(1.0, 1.0, 1.0) }),
        ("Thunderstorm", Conditions { rain: 0.8, thunder: 0.7, wind_speed: 8.0, ..sky(1.0, 1.0, 1.0) }),
        ("Sleet", Conditions { rain: 0.5, sleet: 1.0, ..sky(1.0, 0.9, 0.7) }),
        ("Hail", Conditions { rain: 0.5, hail: 1.0, ..sky(1.0, 0.9, 0.7) }),
        ("Snow and sleet", Conditions { rain: 0.15, sleet: 1.0, snow: 0.3, ..sky(1.0, 0.9, 0.7) }),
        ("Light snow", Conditions { snow: 0.3, ..sky(0.9, 0.8, 0.5) }),
        ("Snow", Conditions { snow: 0.6, ..sky(1.0, 0.9, 0.7) }),
        ("Heavy snow", Conditions { snow: 0.95, wind_speed: 7.0, ..sky(1.0, 1.0, 1.0) }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cloud_texture_unpacks() {
        let t = cloud_texture().unwrap();
        assert_eq!(t.levels.len(), (t.slices * t.mips) as usize);
        assert_eq!(t.levels[0].len() as u32, t.width * t.height);
        assert_eq!(t.levels.last().unwrap().end, t.data.len());
    }

    #[test]
    fn a_damaged_cloud_texture_is_refused() {
        assert!(unpack(&[]).is_none());
        assert!(unpack(&CLOUDS[..CLOUDS.len() / 2]).is_none());
        let pack = |data: &[u8]| miniz_oxide::deflate::compress_to_vec(data, 1);
        let head = |numbers: [u32; 4]| numbers.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        assert!(unpack(&pack(&[0; 7])).is_none());
        for numbers in [[0; 4], [u32::MAX; 4], [8, 8, 1, 0], [8, 8, 0, 1], [6, 8, 1, 1], [8, 8, 1, 9], [8, 8, 1, 1]] {
            assert!(unpack(&pack(&head(numbers))).is_none(), "{numbers:?}");
        }
        let whole = [head([8, 8, 1, 2]), vec![0; 80]].concat();
        assert_eq!(unpack(&pack(&whole)).unwrap().levels, [16..80, 80..96]);
    }

    #[test]
    fn only_a_clear_sky_skips_the_clouds() {
        for (name, weather) in presets() {
            assert_eq!(clouds_showing(&weather) || soft_showing(&weather), name != "Clear", "{name}");
        }
    }
}
