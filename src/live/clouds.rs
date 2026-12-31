//! Turns the forecast's cloud figures into the sky a person would see.
//!
//! The figures can't be drawn as they come. The three heights are from other sources than
//! the total, and can say 90% low cloud in an hour that is clear. And the drawing closes
//! the sky for low cloud only, while a grey day is often all middle cloud.

pub struct Sky {
    pub total: f32,
    /// Low, middle, high, as the drawing needs them.
    pub layers: [f32; 3],
}

pub fn settle(code: u32, total: Option<f32>, layers: [Option<f32>; 3]) -> Sky {
    let highest = layers.iter().flatten().copied().reduce(f32::max);
    let total = total.or(highest).unwrap_or(match code {
        0 => 0.0,
        1 => 0.25,
        2 => 0.5,
        _ => 1.0,
    });
    // Without any heights, take it for ordinary low cloud.
    let missing = if highest.is_none() { total } else { 0.0 };
    let [mut low, mut mid, high] = layers.map(|l| l.unwrap_or(0.0).min(total));
    low = low.max(missing);
    // Cloud that no height accounts for.
    let seen = 1.0 - (1.0 - low) * (1.0 - mid) * (1.0 - high);
    if total > seen + 0.15 {
        if mid > low {
            mid = total;
        } else {
            low = total;
        }
    }
    // A sheet of middle cloud is as grey as a low one. High cloud isn't: the sun shines
    // through it, even when it covers everything and the forecast calls that overcast.
    let sheet = ((mid - 0.65) / 0.3).clamp(0.0, 1.0);
    low = low.max(sheet * total);
    if code == 0 {
        // A clear hour may have up to a quarter of cloud, which already draws as a fair
        // few. Leave just a trace, growing towards what the next step up shows.
        let trace = (total / 0.25).min(1.0);
        return Sky { total, layers: [low, mid, high].map(|l| l * trace) };
    }
    Sky { total, layers: [low, mid, high] }
}

/// The low cloud that rain, snow or a storm needs above it.
pub fn for_showers(code: u32, total: f32) -> f32 {
    // A forecast square is several km wide. Half covered and raining means a passing
    // shower with some blue around it.
    let least = if code >= 95 { 1.0 } else { 0.72 };
    total.max(least)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn low(code: u32, total: f32, layers: [f32; 3]) -> f32 {
        settle(code, Some(total), layers.map(Some)).layers[0]
    }

    #[test]
    fn a_clear_hour_stays_clear() {
        // Tromso, 30 December 2026.
        assert!(low(0, 0.08, [0.90, 0.0, 0.0]) < 0.03);
        assert_eq!(low(0, 0.25, [0.25, 0.0, 0.0]), 0.25);
    }

    #[test]
    fn a_middle_sheet_is_grey_and_a_high_one_is_not() {
        // Sapporo, where the airport reported overcast at 7,000 feet.
        assert!(low(3, 0.98, [0.17, 0.95, 0.48]) > 0.95);
        // Jakarta, where it reported a few clouds.
        assert!(low(3, 0.96, [0.13, 0.10, 0.95]) < 0.2);
    }

    #[test]
    fn cloud_without_a_height_is_not_lost() {
        assert_eq!(low(3, 1.0, [0.3, 0.1, 0.0]), 1.0);
        assert_eq!(settle(3, None, [None; 3]).layers, [1.0, 0.0, 0.0]);
        assert_eq!(settle(2, Some(0.6), [None; 3]).layers, [0.6, 0.0, 0.0]);
        assert_eq!(settle(0, None, [None; 3]).layers, [0.0; 3]);
    }

    #[test]
    fn storms_close_the_sky() {
        assert_eq!(for_showers(95, 0.4), 1.0);
        assert_eq!(for_showers(80, 1.0), 1.0);
        assert!(for_showers(80, 0.4) < 0.8);
    }
}
