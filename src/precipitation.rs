//! What rain, snow and lightning need from the processor. Owner: see PARTS.md.

use crate::state::Conditions;

/// Whether lightning may light the clouds up, which has to be drawn on every frame.
pub fn flashing(w: &Conditions) -> bool {
    w.thunder >= 0.01
}

/// The widest or tallest picture that gets more particles still, in squares of its shorter
/// side: three monitors joined into one. Beyond that is only a window pulled into a strip.
const MOST_AREA: f32 = 6.0;

/// How many particles to draw at this size, each two triangles. 0 skips the pass.
/// shaders/precipitation.hlsl splits them up the same way: bolt, rain, streaks,
/// splashes, snow, lying snow.
pub fn particles(weather: &Conditions, size: (u32, u32)) -> u32 {
    // How many squares of the shorter side fit into the picture.
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let area = (w.max(h) / w.min(h)).min(MOST_AREA);
    // Whatever a forecast says, and also if it is not a number.
    let amount = |a: f32| if a > 0.0 { a.min(1.0) } else { 0.0 };
    let (rain, snow) = (amount(weather.rain), amount(weather.snow));
    let share = |most: f32, amount: f32| {
        (most * amount.powf(0.7) * area / 1.78).ceil() as u32
    };
    let bolt = if weather.thunder > 0.0 { 216 } else { 0 };
    let (drops, flakes) = (share(640.0, rain), share(1500.0, snow));
    let streaks = (1500.0 * (rain * 2.0 - 1.0).max(0.0) * area / 1.78).ceil() as u32;
    // One drop in ten splashes into three dots; one flake in five also lies on the ground.
    bolt + drops + streaks + drops / 10 * 3 + flakes + flakes / 5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_follow_the_weather() {
        let size = (1920, 1080);
        assert_eq!(particles(&Conditions::default(), size), 0);
        let trace = Conditions { rain: 0.05, ..Default::default() };
        let heavy = Conditions { rain: 1.0, ..Default::default() };
        assert!(particles(&trace, size) > 30);
        assert_eq!(particles(&heavy, size), particles(&heavy, (1080, 1920)));
        assert!(particles(&heavy, size) > 5 * particles(&trace, size));
    }

    #[test]
    fn no_size_or_amount_asks_for_too_many() {
        let all = |amount| Conditions { rain: amount, snow: amount, thunder: amount, ..Default::default() };
        let most = particles(&all(1.0), (5760, 1080)) * 9 / 8;
        for size in [(0, 0), (1, 1), (10_000, 1), (1, 10_000), (15_360, 2160), (7680, 4320)] {
            for amount in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 1e-30, 1.0, 50.0] {
                let count = particles(&all(amount), size);
                assert!(count <= most, "{size:?}, {amount}: {count}");
            }
        }
        let size = (1920, 1080);
        assert_eq!(particles(&all(f32::NAN), size), 0);
        assert_eq!(particles(&all(50.0), size), particles(&all(1.0), size));
    }

    #[test]
    fn the_shader_counts_the_same() {
        let shader = include_str!("../shaders/precipitation.hlsl");
        for line in [
            "WX_MOST_AREA = 6.0;",
            "WX_BOLT = 216;",
            "WX_SPLASHING = 10;",
            "WX_DOTS = 3;",
            "WX_SETTLING = 5;",
            "ceil(640.0 * pow(raining, 0.7) * area)",
            "ceil(1500.0 * saturate(raining * 2.0 - 1.0) * area)",
            "1500.0 * pow(saturate(snow), 0.7) * area",
        ] {
            assert!(shader.contains(line), "{line}");
        }
    }
}
