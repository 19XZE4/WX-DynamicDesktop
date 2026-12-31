//! The scenes: one designed sky for each time of day. A scene holds its colours, its light
//! and the place of its sun, moves in its own way, and then fades into the next.

use super::palette::{blend, hex, Rgb};
use super::smooth;

pub const COUNT: usize = 9;
/// In the order of the day. The preview lists them by these names.
pub const NAMES: [&str; COUNT] = [
    "Night", "Dawn", "Sunrise", "Morning", "Midday", "Afternoon", "Golden hour", "Sunset", "Dusk",
];
pub const NIGHT: usize = 0;
pub const DAWN: usize = 1;
pub const SUNRISE: usize = 2;
pub const MORNING: usize = 3;
pub const MIDDAY: usize = 4;
pub const AFTERNOON: usize = 5;
pub const GOLDEN: usize = 6;
pub const SUNSET: usize = 7;
pub const DUSK: usize = 8;

/// How much of each scene is showing; the shares add up to 1. Usually one scene is at 1.
/// Around each change two are mixed, for about a quarter of an hour.
///
/// `altitude` is the sun's, in degrees. `east` is how far east it stands, from 1 to -1,
/// which is the time of day whatever the season: midday lasts about two hours either way.
pub fn shares(altitude: f32, east: f32) -> [f32; COUNT] {
    let before_noon = smooth(-0.04, 0.04, east);
    let after_noon = 1.0 - before_noon;
    // Each step says how far the sky has got past one boundary.
    let dark = 1.0 - smooth(-13.0, -10.5, altitude);
    let below = 1.0 - smooth(-5.0, -2.5, altitude);
    let high_morning = smooth(5.0, 7.5, altitude);
    let past_sunset = smooth(2.0, 4.5, altitude);
    let past_golden = smooth(12.0, 14.5, altitude);
    let midday = 1.0 - smooth(0.49, 0.58, east.abs());

    let mut s = [0.0; COUNT];
    s[NIGHT] = dark;
    let twilight = below - dark;
    s[DAWN] = twilight * before_noon;
    s[DUSK] = twilight * after_noon;
    let up = 1.0 - below;
    s[SUNRISE] = up * before_noon * (1.0 - high_morning);
    s[SUNSET] = up * after_noon * (1.0 - past_sunset);
    let day = up * (before_noon * high_morning + after_noon * past_sunset);
    s[MIDDAY] = day * midday;
    s[MORNING] = day * (1.0 - midday) * before_noon;
    s[GOLDEN] = day * (1.0 - midday) * after_noon * (1.0 - past_golden);
    s[AFTERNOON] = day * (1.0 - midday) * after_noon * past_golden;
    s
}

/// Everything that sets one scene apart. Strengths run from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub stops: [Rgb; 4],
    pub sun_color: Rgb,
    /// Direct light on clouds.
    pub cloud_light: Rgb,
    pub day: f32,
    pub sun: [f32; 2],
    pub disc: f32,
    pub glow: f32,
    pub low: f32,
    pub stars: f32,
    /// Rainbow ring and lens ghosts.
    pub lens: f32,
    /// Broad shafts of light that wander round the sun.
    pub beams: f32,
    /// Light that drifts along the horizon.
    pub mist: f32,
}

struct Design {
    stops: [u32; 4],
    sun_color: u32,
    cloud_light: u32,
    day: f32,
    /// For a view with the morning on the left.
    sun: [f32; 2],
    disc: f32,
    glow: f32,
    low: f32,
    stars: f32,
    lens: f32,
    beams: f32,
    mist: f32,
}

const DESIGNS: [Design; COUNT] = [
    // Night: stars that drift and twinkle, now and then a shooting star.
    Design {
        stops: [0x080918, 0x181A30, 0x23273F, 0x2D3C5E],
        sun_color: 0x6F8FD8, cloud_light: 0x12141F, day: 0.0,
        sun: [0.5, 1.6], disc: 0.0, glow: 0.0, low: 1.0,
        stars: 1.0, lens: 0.0, beams: 0.0, mist: 0.0,
    },
    // Dawn: the last stars, and rose light creeping along the horizon.
    Design {
        stops: [0x1C2A4E, 0x353E68, 0x65557F, 0xA86C82],
        sun_color: 0xF08C8C, cloud_light: 0x6E6A92, day: 0.12,
        sun: [0.24, 1.14], disc: 0.0, glow: 0.65, low: 1.0,
        stars: 0.45, lens: 0.0, beams: 0.0, mist: 0.75,
    },
    // Sunrise: the sun on the horizon, with shafts of light fanning out of it.
    Design {
        stops: [0x2F5690, 0x687AAB, 0xBC909F, 0xF3AA86],
        sun_color: 0xFFA868, cloud_light: 0xF6B59C, day: 0.65,
        sun: [0.24, 0.83], disc: 1.0, glow: 1.0, low: 1.0,
        stars: 0.0, lens: 0.0, beams: 0.90, mist: 0.55,
    },
    // Morning: fresh and clear, pale at the bottom, a bright sun on the left.
    Design {
        stops: [0x1D5496, 0x3D77B7, 0x76A5D4, 0xB9D3EC],
        sun_color: 0xFFEBCF, cloud_light: 0xFFF3E2, day: 1.0,
        sun: [0.21, 0.19], disc: 1.0, glow: 1.0, low: 0.15,
        stars: 0.0, lens: 0.70, beams: 0.30, mist: 0.0,
    },
    // Midday: deep blue, the sun at the very top with its rainbow ring.
    Design {
        stops: [0x1F5796, 0x2B68AC, 0x4383C9, 0x5F9CE0],
        sun_color: 0xFFF8EC, cloud_light: 0xFFFAF2, day: 1.0,
        sun: [0.50, 0.05], disc: 1.0, glow: 1.0, low: 0.0,
        stars: 0.0, lens: 1.0, beams: 0.0, mist: 0.0,
    },
    // Afternoon: softer and a little warmer, the sun high on the right.
    Design {
        stops: [0x225896, 0x3A71B0, 0x6697CA, 0xA3C2E0],
        sun_color: 0xFFF0D6, cloud_light: 0xFFF6E6, day: 1.0,
        sun: [0.76, 0.12], disc: 1.0, glow: 1.0, low: 0.0,
        stars: 0.0, lens: 1.0, beams: 0.20, mist: 0.0,
    },
    // Golden hour: honey-coloured haze, long slow shafts.
    Design {
        stops: [0x38608F, 0x7C90A9, 0xC8AF8B, 0xF4C47F],
        sun_color: 0xFFCB82, cloud_light: 0xFFDDB0, day: 0.95,
        sun: [0.79, 0.46], disc: 1.0, glow: 1.0, low: 0.80,
        stars: 0.0, lens: 0.25, beams: 0.75, mist: 0.45,
    },
    // Sunset: the strongest colours of the day.
    Design {
        stops: [0x39498A, 0x7A6B9D, 0xCB7F7C, 0xF69A58],
        sun_color: 0xFF9248, cloud_light: 0xF49C78, day: 0.60,
        sun: [0.77, 0.84], disc: 1.0, glow: 1.0, low: 1.0,
        stars: 0.0, lens: 0.0, beams: 0.80, mist: 0.65,
    },
    // Dusk: the afterglow moves along the horizon and the first stars come out.
    Design {
        stops: [0x1D2650, 0x40406E, 0x77587B, 0xB4705F],
        sun_color: 0xF07E50, cloud_light: 0x74607F, day: 0.12,
        sun: [0.77, 1.15], disc: 0.0, glow: 0.65, low: 1.0,
        stars: 0.50, lens: 0.0, beams: 0.0, mist: 0.75,
    },
];

/// The scenes mixed in these shares.
pub fn look(shares: &[f32; COUNT], morning_on_left: bool) -> Look {
    let mut out = Look::default();
    let mut so_far = 0.0;
    for (design, &share) in DESIGNS.iter().zip(shares) {
        if share <= 0.0 {
            continue;
        }
        so_far += share;
        // Mixing each into the ones before it gives every scene its share in the end.
        let t = share / so_far;
        let add = |a: &mut f32, b: f32| *a += (b - *a) * t;
        for (a, b) in out.stops.iter_mut().zip(design.stops) {
            *a = blend(*a, hex(b), t);
        }
        out.sun_color = blend(out.sun_color, hex(design.sun_color), t);
        out.cloud_light = blend(out.cloud_light, hex(design.cloud_light), t);
        add(&mut out.sun[0], if morning_on_left { design.sun[0] } else { 1.0 - design.sun[0] });
        add(&mut out.sun[1], design.sun[1]);
        add(&mut out.day, design.day);
        add(&mut out.disc, design.disc);
        add(&mut out.glow, design.glow);
        add(&mut out.low, design.low);
        add(&mut out.stars, design.stars);
        add(&mut out.lens, design.lens);
        add(&mut out.beams, design.beams);
        add(&mut out.mist, design.mist);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_always_add_up() {
        for altitude in -90..=90 {
            for east in -20..=20 {
                let s = shares(altitude as f32, east as f32 / 20.0);
                assert!((s.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{altitude} {east} {s:?}");
                assert!(s.iter().all(|&v| v >= 0.0));
            }
        }
    }
}
