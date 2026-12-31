//! The sky itself: its colours through the day, the sun, the moon and the stars.
//!
//! `light` turns a moment and a place into colours and positions, on the processor, once
//! per frame. `sky.hlsl` paints them.

mod astro;
#[cfg(windows)]
mod draw;
mod palette;

#[cfg(windows)]
pub use draw::Sky;

use crate::scene::{Scene, SkyLight, Weather};
use astro::{altitude, dot, Dir};
use palette::Rgb;
use std::time::Duration;

/// Everything the shader needs, laid out as its constant buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paint {
    size: [f32; 2],
    time: f32,
    /// How visible the stars are.
    stars: f32,
    /// Gradient stops from top to bottom; the fourth value is the height, 0 to 1.
    sky: [[f32; 4]; 4],
    sun: [f32; 2],
    /// Strength of the disc and its rays.
    sun_disc: f32,
    /// 1 near the horizon, where the sun is a soft orange ball, 0 high up.
    sun_low: f32,
    sun_color: Rgb,
    /// Strength of the light spread around the sun, which outlasts the disc.
    sun_glow: f32,
    moon: [f32; 2],
    moon_disc: f32,
    moon_glow: f32,
    /// Direction of the light falling on the moon: right, down, towards the viewer.
    moon_lit: [f32; 3],
    /// How far the stars have turned, radians clockwise.
    turn: f32,
    /// Head of a shooting star, and its tail as an offset from the head.
    meteor: [f32; 4],
    meteor_light: f32,
    pad: [f32; 3],
}

/// Position on screen, looking towards the equator: rises on the left in the north, on the
/// right in the south. The whole path from horizon to horizon is kept in view.
fn place(d: Dir, facing: f64) -> [f32; 2] {
    let climb = (1.0 - (-2.3 * d[2]).exp()) / (1.0 - (-2.3f64).exp());
    [(0.5 - 0.42 * facing * d[0]) as f32, (0.88 - 0.77 * climb) as f32]
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// How much the weather hides the sky behind it, and how much it darkens the day.
fn cover(w: &Weather) -> (f32, f32) {
    let open = (1.0 - w.cloud_low.clamp(0.0, 1.0))
        * (1.0 - 0.85 * w.cloud_mid.clamp(0.0, 1.0))
        * (1.0 - 0.35 * w.cloud_high.clamp(0.0, 1.0));
    let wet = 1.0 - (-0.35 * w.rain.max(0.0) - 0.25 * w.snow.max(0.0)).exp();
    let hidden = smooth(0.45, 1.0, 1.0 - open).max(0.9 * wet).max(w.thunder).max(w.fog).min(1.0);
    let gloom = (0.22 * hidden + 0.28 * wet + 0.30 * w.thunder).min(0.65);
    (hidden, gloom)
}

pub fn light(scene: &Scene) -> SkyLight {
    paint(scene, [1.0, 1.0]).0
}

/// How long the picture can stay up before a new one is worth drawing. A clear sky changes
/// slowly; only a shooting star needs to be smooth.
pub fn frame_time(scene: &Scene) -> Duration {
    let (_, paint) = paint(scene, [1.0, 1.0]);
    Duration::from_millis(if paint.meteor_light > 0.0 {
        16
    } else if paint.stars > 0.02 || paint.sun_disc > 0.02 {
        83
    } else {
        1000
    })
}

pub fn paint(scene: &Scene, size: [f32; 2]) -> (SkyLight, Paint) {
    let bodies = astro::bodies(scene.unix, scene.latitude, scene.longitude);
    let facing = if scene.latitude < 0.0 { -1.0 } else { 1.0 };
    let sun_altitude = altitude(bodies.sun) as f32;
    let moon_altitude = altitude(bodies.moon) as f32;
    let (hidden, gloom) = cover(&scene.weather);
    let clear = 1.0 - hidden;

    // East is morning. Blending over a wide band keeps polar summers, where the sun skims
    // the horizon at midnight, from switching between the two.
    let morning = smooth(-0.35, 0.35, bodies.sun[0] as f32);
    let day = smooth(-8.0, 6.0, sun_altitude);
    let low = 1.0 - smooth(2.0, 22.0, sun_altitude);

    let mut stops = palette::sky(sun_altitude, morning);
    let average: Rgb = std::array::from_fn(|i| stops.iter().map(|s| s[i]).sum::<f32>() / 4.0);
    for stop in &mut stops {
        // Under cloud the sky loses its colour and most of its gradient, then darkens.
        let flat = mix(*stop, average, 0.45 * hidden);
        let grey = palette::luminance(flat);
        let tint = mix([0.90, 0.98, 1.12], [0.94, 1.0, 1.06], day);
        *stop = mix(flat, tint.map(|t| t * grey), 0.80 * hidden).map(|v| v * (1.0 - gloom));
    }

    // Moon phase: the angle between the two as seen from here.
    let toward_sun = dot(bodies.sun, bodies.moon);
    let full = (0.5 - 0.5 * toward_sun) as f32;
    let night = 1.0 - smooth(-10.0, 0.0, sun_altitude);
    let moon_up = smooth(-1.5, 4.0, moon_altitude);
    let moonlight = full * full * moon_up * night;
    let moon_lit = moon_light_direction(&bodies, facing);

    // Moonlight lifts a dark sky a little.
    for stop in &mut stops {
        *stop = std::array::from_fn(|i| stop[i] + [0.010, 0.018, 0.034][i] * moonlight * clear);
    }

    let sun_color = palette::sunlight(sun_altitude);
    let sun_up = smooth(-1.6, 0.6, sun_altitude);
    let direct = mix([0.07, 0.08, 0.13], [0.42, 0.50, 0.68], moonlight);
    let direct = mix(direct, palette::cloud_light(sun_altitude, morning), day);
    let shadow = mix(stops[1], stops[2], 0.5).map(|v| v * (0.80 + 0.05 * day));

    let sun = place(bodies.sun, facing);
    let moon = place(bodies.moon, facing);
    let (meteor, meteor_light) = meteor(scene.seconds);
    let stars = (1.0 - smooth(-13.0, -4.0, sun_altitude)) * (1.0 - 0.30 * moonlight) * clear;
    let paint = Paint {
        size,
        // Wrapped where every movement in the shader repeats, to keep it precise for days.
        time: scene.seconds.rem_euclid(TIME_WRAP) as f32,
        stars,
        sky: std::array::from_fn(|i| [stops[i][0], stops[i][1], stops[i][2], palette::HEIGHTS[i]]),
        sun,
        sun_disc: sun_up * clear,
        sun_low: low,
        sun_color,
        sun_glow: smooth(-9.0, 3.0, sun_altitude) * clear,
        moon,
        moon_disc: moon_up * clear * (1.0 - 0.62 * smooth(-6.0, 8.0, sun_altitude)),
        moon_glow: moonlight * clear,
        moon_lit,
        turn: (bodies.sidereal * facing) as f32,
        meteor,
        meteor_light: if stars > 0.5 { meteor_light * stars } else { 0.0 },
        pad: [0.0; 3],
    };
    let light = SkyLight {
        sun,
        moon,
        sun_altitude,
        moon_altitude,
        moonlight,
        day,
        top: stops[0],
        middle: mix(stops[1], stops[2], 0.4),
        horizon: stops[3],
        direct,
        shadow,
    };
    (light, paint)
}

const TIME_WRAP: f64 = 3600.0;

/// The sunlight on the moon, in the screen's directions at the moon.
fn moon_light_direction(b: &astro::Bodies, facing: f64) -> [f32; 3] {
    let m = b.moon;
    let along = dot(b.sun, m);
    let across: Dir = std::array::from_fn(|i| b.sun[i] - along * m[i]);
    // To the right, seen facing the moon, is m x up. Straight overhead it has no direction,
    // so lean on the way the view faces.
    let mut right = [m[1], -m[0], 0.0];
    let length = dot(right, right).sqrt();
    if length < 0.05 {
        right = [-facing, 0.0, 0.0];
    } else {
        right = right.map(|v| v / length);
    }
    let up = [
        right[1] * m[2] - right[2] * m[1],
        right[2] * m[0] - right[0] * m[2],
        right[0] * m[1] - right[1] * m[0],
    ];
    [dot(across, right) as f32, -dot(across, up) as f32, -along as f32]
}

/// A shooting star now and then: head position, tail offset, and brightness.
fn meteor(seconds: f64) -> ([f32; 4], f32) {
    const EVERY: f64 = 75.0;
    const LASTS: f32 = 0.9;
    let turn = (seconds / EVERY).floor();
    let random = |n: u32| {
        let mut h = (turn as i64 as u32).wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B);
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    };
    let start = 5.0 + random(1) * (EVERY as f32 - 10.0);
    let t = ((seconds - turn * EVERY) as f32 - start) / LASTS;
    if !(0.0..1.0).contains(&t) {
        return ([0.0; 4], 0.0);
    }
    let side = if random(2) < 0.5 { -1.0 } else { 1.0 };
    let angle = 0.35 + 0.45 * random(3);
    let (dx, dy) = (side * angle.cos(), angle.sin());
    let run = 0.38 * (1.0 - (1.0 - t) * (1.0 - t));
    let tail = 0.16 * smooth(0.0, 0.3, t);
    let head = [0.15 + 0.7 * random(4) + dx * run * 0.6, 0.05 + 0.3 * random(5) + dy * run];
    ([head[0], head[1], -dx * tail, -dy * tail], smooth(0.0, 0.15, t) * (1.0 - smooth(0.55, 1.0, t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(unix: f64, latitude: f64, longitude: f64) -> Scene {
        Scene { unix, latitude, longitude, seconds: 0.0, weather: Weather::default() }
    }

    /// A day played in 40 seconds at 30 frames a second must not show a step anywhere.
    #[test]
    fn a_sped_up_day_has_no_steps() {
        for (latitude, longitude) in [(51.5, 0.0), (40.7, -74.0), (-33.9, 151.2), (69.6, 18.9), (1.3, 103.8)] {
            for start in [1798700000.0, 1782000000.0, 1790000000.0] {
                let mut last: Option<(SkyLight, Paint)> = None;
                for frame in 0..1200 {
                    let now = paint(&scene(start + frame as f64 * 72.0, latitude, longitude), [1.0, 1.0]);
                    if let Some(last) = last {
                        for (a, b) in last.1.sky.iter().zip(&now.1.sky) {
                            for i in 0..3 {
                                assert!((a[i] - b[i]).abs() < 0.02, "{latitude} {start} frame {frame}: {a:?} {b:?}");
                            }
                        }
                        for i in 0..3 {
                            assert!((last.0.direct[i] - now.0.direct[i]).abs() < 0.03);
                        }
                        let strengths = |p: &Paint| [p.stars, p.sun_disc, p.sun_glow, p.moon_disc, p.moon_glow];
                        for (a, b) in strengths(&last.1).iter().zip(strengths(&now.1)) {
                            assert!((a - b).abs() < 0.30, "{latitude} {start} frame {frame}");
                        }
                        if now.0.sun_altitude > -2.0 {
                            assert!((last.0.sun[0] - now.0.sun[0]).abs() < 0.01);
                            assert!((last.0.sun[1] - now.0.sun[1]).abs() < 0.02);
                        }
                    }
                    last = Some(now);
                }
            }
        }
    }

    #[test]
    fn sun_crosses_the_screen_the_right_way() {
        // Spring equinox 2027 at longitude 0.
        let noon = 1805889600.0;
        for (latitude, left_first) in [(50.0, true), (-50.0, false)] {
            let morning = light(&scene(noon - 4.0 * 3600.0, latitude, 0.0));
            let midday = light(&scene(noon, latitude, 0.0));
            let evening = light(&scene(noon + 4.0 * 3600.0, latitude, 0.0));
            assert_eq!(morning.sun[0] < evening.sun[0], left_first);
            assert!(midday.sun[1] < morning.sun[1] && midday.sun[1] < evening.sun[1]);
            assert!(midday.day > 0.99);
        }
    }

    #[test]
    fn phases_of_the_moon() {
        // Full moon 2027-01-22 12:17 UTC, new moon 2027-01-07 20:24 UTC.
        assert!(paint(&scene(1800620220.0, 50.0, 0.0), [1.0, 1.0]).1.moon_lit[2] > 0.98);
        assert!(paint(&scene(1799353440.0, 50.0, 0.0), [1.0, 1.0]).1.moon_lit[2] < -0.98);
    }

    #[test]
    fn cloud_takes_the_sun_and_stars_away() {
        let mut s = scene(1805889600.0, 50.0, 0.0);
        s.weather.cloud_low = 1.0;
        assert!(paint(&s, [1.0, 1.0]).1.sun_disc < 0.01);
        s.unix += 43200.0;
        assert!(paint(&s, [1.0, 1.0]).1.stars < 0.01);
        assert_eq!(size_of::<Paint>() % 16, 0);
    }
}
