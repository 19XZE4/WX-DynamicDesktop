//! What rain, snow and lightning need from the processor. Owner: see PARTS.md.

use crate::state::Conditions;

/// Whether lightning may light the clouds up, which has to be drawn on every frame.
pub fn flashing(w: &Conditions) -> bool {
    w.thunder >= 0.01
}

/// How many particles to draw at this size, each two triangles. 0 skips the pass.
/// shaders/precipitation.hlsl splits them up the same way: bolt, rain, streaks,
/// splashes, snow, lying snow.
pub fn particles(weather: &Conditions, size: (u32, u32)) -> u32 {
    // How many squares of the shorter side fit into the picture.
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let area = w.max(h) / w.min(h);
    let share = |most: f32, amount: f32| {
        (most * amount.max(0.0).powf(0.7) * area / 1.78).ceil() as u32
    };
    let bolt = if weather.thunder > 0.0 { 216 } else { 0 };
    let (drops, flakes) = (share(560.0, weather.rain), share(3300.0, weather.snow));
    let streaks = (1500.0 * (weather.rain * 2.0 - 1.0).clamp(0.0, 1.0) * area / 1.78).ceil() as u32;
    // One drop in ten splashes into three dots; one flake in ten also lies on the ground.
    bolt + drops + streaks + drops / 10 * 3 + flakes + flakes / 10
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
}
