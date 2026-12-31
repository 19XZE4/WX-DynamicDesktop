//! Sun, moon and star positions for a time and place. Owner: stage 2.
//! Placeholder: the sun goes round once a day, highest at local noon.

use crate::state::{Celestial, Place};

pub fn celestial(unix: f64, place: Place) -> Celestial {
    let solar_hours = (unix / 3600.0 + place.longitude / 15.0).rem_euclid(24.0);
    let angle = (solar_hours - 12.0) / 24.0 * std::f64::consts::TAU;
    let sun = [angle.sin() as f32, angle.cos() as f32, 0.0];
    Celestial {
        sun,
        sun_altitude: sun[1].asin().to_degrees(),
        morning: (0.5 - 2.0 * sun[0]).clamp(0.0, 1.0),
        moon: [-sun[0], -sun[1], 0.0],
        moon_phase: 0.5,
        star_angle: angle as f32,
    }
}
