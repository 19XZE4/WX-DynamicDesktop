//! The two colours a cloud is painted with: where light lands on it, and where it does not.
//! Matched to the brightest and darkest tenth of the cloud in recordings of Apple's.
//! Owner: the clouds, see PARTS.md.

use super::palette::{blend, hex, Rgb};
use super::scenes::COUNT;
use super::smooth;
use crate::state::Conditions;

/// Lit and shaded.
type Pair = [u32; 2];

/// Separate clouds, and a bank of cloud with blue sky under it, for every scene in the order
/// of the day.
const OPEN: [[Pair; 2]; COUNT] = [
    [[0x434167, 0x181730], [0x40405F, 0x15152A]], // night
    [[0x7C729F, 0x3E3B60], [0x766C9D, 0x46426A]], // dawn
    [[0xDCA8B8, 0x7E6A8C], [0xCFA0B0, 0x7F6E90]], // sunrise
    [[0xE2E3EE, 0x878CA6], [0xD6D0DC, 0x8C889D]], // morning
    [[0xE2E3EE, 0x878CA6], [0xD6D0DC, 0x8C889D]], // midday
    [[0xE2E3EE, 0x878CA6], [0xD6D0DC, 0x8C889D]], // afternoon
    [[0xE8D2C4, 0x8F8FA8], [0xD2C2BE, 0x8B8AA4]], // golden hour
    [[0xDCA6AE, 0x80708E], [0xCE9FA8, 0x7E7090]], // sunset
    [[0xBE8A9A, 0x544A70], [0xA88492, 0x565072]], // dusk
];

/// Closed cloud by night, in low sun and by day.
type Times = [Pair; 3];
const DRY: Times = [[0x484B58, 0x1A1D29], [0xB4C2D2, 0x96A4B5], [0x8E919F, 0x41455A]];
const DRIZZLE: Times = [[0x484A5E, 0x1A1C2B], [0x6C7488, 0x3A4254], [0xFFFFFF, 0x7A889F]];
const RAIN: Times = [[0x383A4A, 0x10121F], [0x545A6C, 0x2E3546], [0x9096AA, 0x5D677C]];
const HEAVY: Times = [[0x68727E, 0x242A34], [0x565E6B, 0x2C323E], [0x5A6173, 0x3B4150]];
const SNOW: Times = [[0x646980, 0x40455A], [0x8492AC, 0x64728C], [0xA6B4D0, 0x8392AE]];

/// `scenes` as in `Celestial`, `heavy` as in `overcast`, `moonlight` from 0 to 1.
pub fn pair(scenes: &[f32; COUNT], day: f32, w: &Conditions, heavy: f32, moonlight: f32) -> [Rgb; 2] {
    let falls = |amount: f32| (4.0 * amount).min(1.0);
    let (wet, snow) = (smooth(0.0, 0.08, w.rain.max(w.thunder)), falls(w.snow));
    let bank = smooth(0.35, 0.60, w.cloud_low);
    let closed = smooth(0.55, 0.95, w.cloud_low);
    let low = (day / 0.45).min(1.0);
    let high = ((day - 0.45) / 0.40).clamp(0.0, 1.0);
    std::array::from_fn(|side| {
        let mut open = [0.0; 3];
        let mut so_far = 0.0;
        for (&[apart, together], &share) in OPEN.iter().zip(scenes) {
            if share > 0.0 {
                so_far += share;
                open = blend(open, blend(hex(apart[side]), hex(together[side]), bank), share / so_far);
            }
        }
        // The moon lifts the lit side a little.
        open = open.map(|v| v * (1.0 + 0.25 * moonlight * (1 - side) as f32));
        let at = |t: &Times| blend(blend(hex(t[0][side]), hex(t[1][side]), low), hex(t[2][side]), high);
        let rain = blend(at(&DRIZZLE), at(&RAIN), smooth(0.10, 0.35, w.rain.max(w.thunder)));
        let rain = blend(rain, at(&HEAVY), heavy);
        blend(open, blend(blend(at(&DRY), at(&SNOW), snow), rain, wet), closed)
    })
}
