//! The two colours a cloud is painted with: where light lands on it, and where it does not.
//! Matched to the brightest and darkest tenth of the cloud in recordings of Apple's, so in the
//! recordings' own brightness: see `as_on_screen` in shaders/common.hlsl.
//! Owner: the clouds, see PARTS.md.

use super::palette::{blend, hex, Rgb};
use super::scenes::{COUNT, DUSK, NIGHT};
use super::smooth;
use crate::state::Conditions;

/// Lit and shaded.
type Pair = [u32; 2];

/// Separate clouds, and a bank of cloud with blue sky under it, for every scene in the order
/// of the day.
const OPEN: [[Pair; 2]; COUNT] = [
    [[0x434167, 0x15142C], [0x3D3F60, 0x11132A]], // night
    [[0x8D81B4, 0x3D3960], [0x7E73A6, 0x3B3760]], // dawn
    [[0xDFA9B4, 0x715E7E], [0xCD9BA7, 0x716282]], // sunrise
    [[0xD2D9E6, 0x79829D], [0xD6D1DD, 0x9593A9]], // morning
    [[0xD2D9E6, 0x79829D], [0xD6D1DD, 0x9593A9]], // midday
    [[0xD2D9E6, 0x79829D], [0xD6D1DD, 0x9593A9]], // afternoon
    [[0xCBC2C9, 0x8D8BA5], [0xC4B8C2, 0x807F9C]], // golden hour
    [[0xE5B2B1, 0x75657C], [0xCD999F, 0x71627E]], // sunset
    [[0xA97A8F, 0x453B62], [0x9A758D, 0x474164]], // dusk
];

/// Closed cloud by night, in low sun and by day.
type Times = [Pair; 3];
const DRY: Times = [[0x484B58, 0x1A1D29], [0xB0B3C0, 0x788398], [0xB6BDC7, 0x2F384A]];
const DRIZZLE: Times = [[0x484A5E, 0x1A1C2B], [0x6C7488, 0x3A4254], [0xFFFFFF, 0x6C829B]];
const RAIN: Times = [[0x313342, 0x0B0D19], [0x656980, 0x333850], [0x9099AD, 0x556279]];
const HEAVY: Times = [[0x68727E, 0x242A34], [0x4D5567, 0x262D3B], [0x515E6E, 0x303B49]];
const STORM: Times = [[0x657682, 0x1A2831], [0x7C8494, 0x363D4C], [0x909FB1, 0x47576A]];
const SNOW: Times = [[0x606B82, 0x3D475C], [0x9EAAC6, 0x7D8BA9], [0xA0B5D2, 0x7D94B1]];

/// How much of the afterglow has left the clouds of dusk, from 0 to 1. In Apple's they are pink
/// with the sun 3° down. With it 9 to 17° down, over Douala at 19:11, they have the colours of
/// night, while the sky below them still shows some dusk.
fn faded(altitude: f32) -> f32 {
    1.0 - smooth(-8.0, -4.0, altitude)
}

/// `scenes` as in `Celestial`, `altitude` the sun's in degrees, `heavy` as in `overcast`, `moonlight` from 0 to 1.
pub fn pair(scenes: &[f32; COUNT], altitude: f32, day: f32, w: &Conditions, heavy: f32, moonlight: f32) -> [Rgb; 2] {
    let falls = |amount: f32| (4.0 * amount).min(1.0);
    let (wet, snow) = (smooth(0.0, 0.08, w.rain.max(w.thunder)), falls(w.snow));
    let bank = smooth(0.35, 0.60, w.cloud_low);
    let closed = smooth(0.55, 0.95, w.cloud_low);
    let low = (day / 0.45).min(1.0);
    let high = ((day - 0.45) / 0.40).clamp(0.0, 1.0);
    let mut scenes = *scenes;
    let faded = scenes[DUSK] * faded(altitude);
    scenes[DUSK] -= faded;
    scenes[NIGHT] += faded;
    std::array::from_fn(|side| {
        let mut open = [0.0; 3];
        let mut so_far = 0.0;
        for (&[apart, together], &share) in OPEN.iter().zip(&scenes) {
            if share > 0.0 {
                so_far += share;
                open = blend(open, blend(hex(apart[side]), hex(together[side]), bank), share / so_far);
            }
        }
        // The moon lifts the lit side a little.
        open = open.map(|v| v * (1.0 + 0.25 * moonlight * (1 - side) as f32));
        let at = |t: &Times| blend(blend(hex(t[0][side]), hex(t[1][side]), low), hex(t[2][side]), high);
        let rain = blend(at(&DRIZZLE), at(&RAIN), smooth(0.10, 0.35, w.rain.max(w.thunder)));
        let rain = blend(rain, blend(at(&HEAVY), at(&STORM), falls(w.thunder)), heavy);
        blend(open, blend(blend(at(&DRY), at(&SNOW), snow), rain, wet), closed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clouds_lose_the_afterglow_before_the_sky_does() {
        let mostly = Conditions { cloud_low: 0.6, ..Default::default() };
        let lit = |scene: usize, altitude| {
            let scenes = std::array::from_fn(|i| (i == scene) as u8 as f32);
            pair(&scenes, altitude, 0.0, &mostly, 0.0, 0.0)[0]
        };
        // Pink just after sunset, as at night once the sun is far down, never back in between.
        assert!(lit(DUSK, -3.0)[0] > 1.5 * lit(NIGHT, -3.0)[0]);
        assert_eq!(lit(DUSK, -9.0), lit(NIGHT, -9.0));
        for i in 0..60 {
            let (now, later) = (lit(DUSK, -3.0 - 0.1 * i as f32), lit(DUSK, -3.1 - 0.1 * i as f32));
            assert!(later[0] <= now[0] && now[0] - later[0] < 0.02, "{i}: {now:?} {later:?}");
        }
    }
}
