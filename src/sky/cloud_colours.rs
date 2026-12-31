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
    [[0x434167, 0x15142C], [0x3D3F60, 0x11132A]], // night
    [[0x7C729F, 0x3E3B60], [0x766C9D, 0x46426A]], // dawn
    [[0xDCA8B8, 0x7E6A8C], [0xCFA0B0, 0x7F6E90]], // sunrise
    [[0xD2D9E6, 0x79829D], [0xD3CEDA, 0x9290A6]], // morning
    [[0xD2D9E6, 0x79829D], [0xD3CEDA, 0x9290A6]], // midday
    [[0xD2D9E6, 0x79829D], [0xD3CEDA, 0x9290A6]], // afternoon
    [[0xD0C8CF, 0x9896AE], [0xCABFC8, 0x8C8BA6]], // golden hour
    [[0xDCA6AE, 0x80708E], [0xCE9FA8, 0x7E7090]], // sunset
    [[0xBE8A9A, 0x544A70], [0xA88492, 0x565072]], // dusk
];

/// Closed cloud by night, in low sun and by day.
type Times = [Pair; 3];
const DRY: Times = [[0x484B58, 0x1A1D29], [0xB0B3C0, 0x788398], [0xAEB5BF, 0x283143]];
const DRIZZLE: Times = [[0x484A5E, 0x1A1C2B], [0x6C7488, 0x3A4254], [0xFFFFFF, 0x6C829B]];
const RAIN: Times = [[0x313342, 0x0B0D19], [0x656980, 0x333850], [0x939CB0, 0x4F5C73]];
const HEAVY: Times = [[0x68727E, 0x242A34], [0x565E6B, 0x2C323E], [0x515E6E, 0x303B49]];
const STORM: Times = [[0x5E6F7B, 0x1D2730], [0x7C8494, 0x363D4C], [0x909EB0, 0x4A5367]];
const SNOW: Times = [[0x606B82, 0x3D475C], [0x9EAAC6, 0x7D8BA9], [0xA0B5D2, 0x7D94B1]];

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
        let rain = blend(rain, blend(at(&HEAVY), at(&STORM), falls(w.thunder)), heavy);
        blend(open, blend(blend(at(&DRY), at(&SNOW), snow), rain, wet), closed)
    })
}
