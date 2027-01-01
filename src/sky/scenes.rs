//! The scenes: one designed sky for each time of day. A scene holds its colours, its light
//! and the place of its sun, moves in its own way, and then fades into the next.

use super::palette::{daylight, blend, hex, Rgb};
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
/// `altitude` is the sun's, in degrees. `hour` is how far east it stands, from 1 to -1,
/// which is the time of day whatever the season: midday lasts about two hours either way.
/// In the half of the day around midnight it runs on, from 1 back to 2 and from -1 to -2.
pub fn shares(altitude: f32, hour: f32) -> [f32; COUNT] {
    let east = if hour.abs() > 1.0 { 2.0 * hour.signum() - hour } else { hour };
    let before_noon = smooth(-0.04, 0.04, east);
    let after_noon = 1.0 - before_noon;
    // Each step says how far the sky has got past one boundary.
    // Apple's dawn begins earlier than its dusk ends.
    let dawn = 2.5 * before_noon;
    let dark = 1.0 - smooth(-13.0 - dawn, -10.5 - dawn, altitude);
    // Apple's evening has begun to darken with the sun 3.4° down, seen in one picture.
    let below = 1.0 - smooth(-5.8, -2.5, altitude);
    let high_morning = smooth(5.0, 7.5, altitude);
    let past_sunset = smooth(0.0, 2.0, altitude);
    // In Apple's the last hour before sunset turns warm, not the hours before it.
    let past_golden = smooth(5.0, 7.5, altitude);
    // Where a winter noon has the sun near the horizon, sunrise goes over into golden hour.
    let midday = high_morning * (1.0 - smooth(0.49, 0.58, hour.abs()));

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

/// For a scene picked by hand: by day the sun is at least high enough to show.
pub fn raise_sun(sky: &mut crate::state::Celestial, scene: usize) {
    if (MORNING..=AFTERNOON).contains(&scene) {
        sky.sun_altitude = sky.sun_altitude.max(20.0);
    }
}

/// Everything that sets one scene apart. Strengths run from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub stops: [Rgb; 4],
    pub sun_color: Rgb,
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
}

struct Design {
    stops: [u32; 4],
    sun_color: u32,
    day: f32,
    /// For a view with the morning on the left.
    sun: [f32; 2],
    disc: f32,
    glow: f32,
    low: f32,
    stars: f32,
    lens: f32,
    beams: f32,
}

// The blue skies take their colours from `daylight`, by the height of the sun.
const DAYLIGHT: [u32; 4] = [0; 4];

// Only the day scenes light the air: in every recording Apple's low-sun skies are plain,
// still gradients.
const DESIGNS: [Design; COUNT] = [
    // Night: still stars that sometimes twinkle, now and then a shooting star.
    Design {
        stops: [0x01010D, 0x0D0F27, 0x19223D, 0x263655],
        sun_color: 0x6F8FD8, day: 0.0,
        sun: [0.5, 1.6], disc: 0.0, glow: 0.0, low: 1.0,
        stars: 1.0, lens: 0.0, beams: 0.0,
    },
    // Dawn: still nearly night, the last stars over a band of aubergine.
    Design {
        stops: [0x050A26, 0x111A3C, 0x2D2C50, 0x51416E],
        sun_color: 0x9A70A8, day: 0.06,
        sun: [0.24, 1.14], disc: 0.0, glow: 0.0, low: 1.0,
        stars: 0.55, lens: 0.0, beams: 0.0,
    },
    // Sunrise: navy to rose. The sun itself stays below the picture, as in Apple's.
    Design {
        stops: [0x112D55, 0x3E416F, 0x726083, 0xA05667],
        sun_color: 0xE0808A, day: 0.40,
        sun: [0.24, 1.10], disc: 0.0, glow: 0.0, low: 1.0,
        stars: 0.0, lens: 0.0, beams: 0.0,
    },
    // Morning: fresh and clear, pale at the bottom, a bright sun on the left.
    Design {
        stops: DAYLIGHT,
        sun_color: 0xFFEBCF, day: 1.0,
        sun: [0.23, 0.08], disc: 1.0, glow: 1.0, low: 0.15,
        stars: 0.0, lens: 0.85, beams: 0.70,
    },
    // Midday: deep blue, the sun at the very top with its rainbow ring.
    Design {
        stops: DAYLIGHT,
        sun_color: 0xFFF8EC, day: 1.0,
        sun: [0.50, 0.05], disc: 1.0, glow: 1.0, low: 0.0,
        stars: 0.0, lens: 1.0, beams: 0.55,
    },
    // Afternoon: softer and a little warmer, the sun high on the right.
    Design {
        stops: DAYLIGHT,
        sun_color: 0xFFF0D6, day: 1.0,
        sun: [0.77, 0.06], disc: 1.0, glow: 1.0, low: 0.0,
        stars: 0.0, lens: 1.0, beams: 0.70,
    },
    // Golden hour: Apple's colours for a sunny early evening. No sun: it has
    // faded out where it stood, as it does there.
    Design {
        stops: [0x263F6F, 0x4F6AA2, 0x8C93B1, 0xDDBA9C],
        sun_color: 0xF6C090, day: 0.85,
        sun: [0.77, 0.06], disc: 0.0, glow: 0.0, low: 0.60,
        stars: 0.0, lens: 0.0, beams: 0.0,
    },
    // Sunset: navy, then mauve, then peach, with the light coming from below the picture.
    Design {
        stops: [0x102A56, 0x454C7C, 0x7B6C83, 0xBD8E75],
        sun_color: 0xF0A070, day: 0.45,
        sun: [0.77, 1.10], disc: 0.0, glow: 0.0, low: 1.0,
        stars: 0.0, lens: 0.0, beams: 0.0,
    },
    // Dusk: the afterglow sinks to a dim band and the first stars come out.
    Design {
        stops: [0x091228, 0x131D39, 0x292A46, 0x4A3C52],
        sun_color: 0xC07858, day: 0.06,
        sun: [0.77, 1.15], disc: 0.0, glow: 0.0, low: 1.0,
        stars: 0.60, lens: 0.0, beams: 0.0,
    },
];

/// The scenes mixed in these shares.
pub fn look(shares: &[f32; COUNT], morning_on_left: bool, altitude: f32) -> Look {
    let mut out = Look::default();
    let mut so_far = 0.0;
    for (scene, (design, &share)) in DESIGNS.iter().zip(shares).enumerate() {
        if share <= 0.0 {
            continue;
        }
        so_far += share;
        // Mixing each into the ones before it gives every scene its share in the end.
        let t = share / so_far;
        let add = |a: &mut f32, b: f32| *a += (b - *a) * t;
        let stops = match scene {
            MORNING..=AFTERNOON => daylight(altitude, (scene == AFTERNOON) as u8 as f32),
            _ => design.stops.map(hex),
        };
        for (a, b) in out.stops.iter_mut().zip(stops) {
            *a = blend(*a, b, t);
        }
        out.sun_color = blend(out.sun_color, hex(design.sun_color), t);
        add(&mut out.sun[0], if morning_on_left { design.sun[0] } else { 1.0 - design.sun[0] });
        add(&mut out.sun[1], design.sun[1]);
        add(&mut out.day, design.day);
        add(&mut out.disc, design.disc);
        add(&mut out.glow, design.glow);
        add(&mut out.low, design.low);
        add(&mut out.stars, design.stars);
        add(&mut out.lens, design.lens);
        add(&mut out.beams, design.beams);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_always_add_up() {
        for altitude in -90..=90 {
            for hour in -40..=40 {
                let s = shares(altitude as f32, hour as f32 / 20.0);
                assert!((s.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{altitude} {hour} {s:?}");
                assert!(s.iter().all(|&v| v >= 0.0));
            }
        }
    }
}
