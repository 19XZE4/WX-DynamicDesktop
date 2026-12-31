//! What rain, snow and lightning need from the processor. Owner: see PARTS.md.

use crate::state::Conditions;

/// Whether lightning may light the clouds up, which has to be drawn on every frame.
pub fn flashing(w: &Conditions) -> bool {
    w.thunder >= 0.01
}

/// The largest picture that gets more particles still, in square units: six monitors with one
/// sky. Beyond that is only a window pulled into a strip.
const MOST_AREA: f32 = 12.0;

/// How many particles to draw in a picture of this size in units, each two triangles. 0 skips the pass.
/// shaders/precipitation.hlsl splits them up the same way: bolt, rain, far rain,
/// splashes, sleet, hail, snow, lying snow.
pub fn particles(weather: &Conditions, units: [f32; 2]) -> u32 {
    let area = (units[0] * units[1]).min(MOST_AREA);
    // Whatever a forecast says, and also if it is not a number.
    let amount = |a: f32| if a > 0.0 { a.min(1.0) } else { 0.0 };
    let (rain, snow) = (amount(weather.rain), amount(weather.snow));
    let (sleet, hail) = (amount(weather.sleet), amount(weather.hail));
    // Sleet and hail take the place of rain.
    let (wet, icy) = (rain * (1.0 - sleet) * (1.0 - hail), rain * sleet * (1.0 - hail));
    let share = |most: f32, amount: f32, power: f32| {
        (most * amount.powf(power) * area / 1.78).ceil() as u32
    };
    let bolt = if weather.thunder > 0.0 { 216 } else { 0 };
    let (near, far) = (share(400.0, wet, 1.6), share(2700.0, wet, 0.7));
    let flakes = share(2800.0, snow, 0.7);
    let ice = share(4500.0, icy, 0.7) + share(2000.0, hail, 0.7);
    // One drop in twenty splashes into three dots; one flake in ten also lies on the ground.
    bolt + near + far + near / 20 * 3 + ice + flakes + flakes / 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_follow_the_weather() {
        let size = [16.0 / 9.0, 1.0];
        assert_eq!(particles(&Conditions::default(), size), 0);
        let trace = Conditions { rain: 0.05, ..Default::default() };
        let heavy = Conditions { rain: 1.0, ..Default::default() };
        assert!(particles(&trace, size) > 30);
        assert_eq!(particles(&heavy, size), particles(&heavy, [1.0, 16.0 / 9.0]));
        assert!(particles(&heavy, size) > 5 * particles(&trace, size));
    }

    #[test]
    fn no_size_or_amount_asks_for_too_many() {
        let all = |amount| Conditions { rain: amount, snow: amount, thunder: amount, hail: amount, ..Default::default() };
        let most = particles(&all(1.0), [12.0, 1.0]);
        for size in [[1.0, 1.0], [10_000.0, 1.0], [1.0, 10_000.0], [7.1, 2.0]] {
            for amount in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 1e-30, 1.0, 50.0] {
                let count = particles(&all(amount), size);
                assert!(count <= most, "{size:?}, {amount}: {count}");
            }
        }
        let size = [16.0 / 9.0, 1.0];
        assert_eq!(particles(&all(f32::NAN), size), 0);
        assert_eq!(particles(&all(50.0), size), particles(&all(1.0), size));
    }

    #[test]
    fn the_shader_counts_the_same() {
        let shader = include_str!("../shaders/precipitation.hlsl");
        for line in [
            "WX_MOST_AREA = 12.0;",
            "WX_BOLT = 216;",
            "WX_SPLASHING = 20;",
            "WX_DOTS = 3;",
            "WX_SETTLING = 10;",
            "ceil(400.0 * pow(raining, 1.6) * area)",
            "ceil(2700.0 * pow(raining, 0.7) * area)",
            "4500.0 * pow(icy, 0.7) * area",
            "2000.0 * pow(saturate(hail), 0.7) * area",
            "2800.0 * pow(saturate(snow), 0.7) * area",
        ] {
            assert!(shader.contains(line), "{line}");
        }
    }
}
