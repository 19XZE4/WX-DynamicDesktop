//! The colours and the light of the sky: turns what is up there and the weather into the
//! values the shaders paint with, on the processor, once per frame. Owner: stage 2.

mod palette;

use crate::state::{Celestial, Conditions};
use palette::Rgb;
use std::time::Duration;

/// The same layout as `SkyLight` in shaders/sky_light.hlsl, which explains the fields.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paint {
    stops: [[f32; 4]; 4],
    direct: Rgb,
    day: f32,
    shadow: Rgb,
    hidden: f32,
    sun_pos: [f32; 2],
    moon_pos: [f32; 2],
    sun_color: Rgb,
    sun_disc: f32,
    moon_lit: [f32; 3],
    moon_disc: f32,
    sun_glow: f32,
    sun_low: f32,
    moonlight: f32,
    stars: f32,
    meteor: [f32; 4],
    meteor_light: f32,
    pad: f32,
    star_turn: [f32; 2],
    glare: Glare,
}

/// Where a direction lands on the screen, as fractions with y down. As in Apple's
/// backgrounds, the sun stays near the top for most of the day and only drops towards the
/// horizon in the last hour or so. Positions stay continuous below it.
fn place(d: [f32; 3], top: f32) -> [f32; 2] {
    const BEND: f32 = 7.0;
    let climb = if d[1] > 0.0 { 1.0 - (-BEND * d[1]).exp() } else { BEND * d[1] };
    [0.5 + 0.34 * d[0], 0.90 - (0.90 - top) * climb]
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How much the weather hides the sky behind it, and how far it darkens it. Ordinary rain
/// and snow look like any closed cloud; only heavy rain and storms are darker.
fn cover(w: &Conditions) -> (f32, f32) {
    let open = (1.0 - w.cloud_low) * (1.0 - 0.85 * w.cloud_mid) * (1.0 - 0.35 * w.cloud_high);
    let falling = 1.0 - (1.0 - w.rain.max(w.snow)).powi(3);
    let hidden = smooth(0.45, 1.0, 1.0 - open).max(0.9 * falling).max(w.thunder).max(w.fog);
    (hidden.min(1.0), smooth(0.6, 1.0, w.rain).max(w.thunder))
}

/// How long a picture of this sky can stay up before a new one is worth drawing: smooth
/// for a shooting star, a few frames a second for twinkling and the sun's slow shimmer.
pub fn frame_time(celestial: &Celestial, weather: &Conditions, time: f32) -> Duration {
    let p = paint(celestial, weather, time);
    // Looks a little ahead, so that the slow pace cannot sleep through a shooting star.
    let soon = meteor(time + 0.1).1 > 0.0 || p.meteor_light > 0.0;
    Duration::from_millis(if soon && p.stars > 0.5 {
        16
    } else if p.stars > 0.02 || p.sun_disc > 0.02 {
        83
    } else {
        1000
    })
}

pub fn paint(sky: &Celestial, weather: &Conditions, time: f32) -> Paint {
    let sun_altitude = sky.sun_altitude;
    let moon_altitude = sky.moon[1].clamp(-1.0, 1.0).asin().to_degrees();
    let (hidden, heavy) = cover(weather);
    let clear = 1.0 - hidden;
    let day = smooth(-8.0, 6.0, sun_altitude);

    let mut stops = palette::sky(sun_altitude, sky.morning);
    for (stop, closed) in stops.iter_mut().zip(palette::overcast(day, heavy)) {
        *stop = mix(*stop, closed, 0.92 * hidden).map(|v| v * (1.0 - 0.06 * weather.thunder));
    }

    // How much of the moon is lit, as seen from here.
    let along = dot(sky.sun, sky.moon);
    let full = 0.5 - 0.5 * along;
    let night = 1.0 - smooth(-10.0, 0.0, sun_altitude);
    let moon_up = smooth(-1.5, 4.0, moon_altitude);
    let moonlight = full * full * moon_up * night * clear;
    for stop in &mut stops {
        *stop = std::array::from_fn(|i| stop[i] + [0.010, 0.018, 0.034][i] * moonlight);
    }

    let direct = mix([0.07, 0.08, 0.13], [0.42, 0.50, 0.68], moonlight);
    let direct = mix(direct, palette::cloud_light(sun_altitude, sky.morning), day);
    let stars = (1.0 - smooth(-13.0, -4.0, sun_altitude)) * (1.0 - 0.30 * moonlight) * clear;
    let (meteor, meteor_light) = meteor(time);
    Paint {
        stops: std::array::from_fn(|i| [stops[i][0], stops[i][1], stops[i][2], palette::HEIGHTS[i]]),
        direct,
        day,
        shadow: mix(stops[1], stops[2], 0.5).map(|v| v * (0.80 + 0.05 * day)),
        hidden,
        sun_pos: place(sky.sun, 0.05),
        moon_pos: place(sky.moon, 0.13),
        sun_color: palette::sunlight(sun_altitude),
        sun_disc: smooth(-1.6, 0.6, sun_altitude) * clear,
        moon_lit: moon_lit(sky.sun, sky.moon),
        moon_disc: moon_up * clear * (1.0 - 0.62 * smooth(-6.0, 8.0, sun_altitude)),
        sun_glow: smooth(-9.0, 3.0, sun_altitude) * clear,
        sun_low: 1.0 - smooth(2.0, 22.0, sun_altitude),
        moonlight,
        stars,
        meteor,
        meteor_light: if stars > 0.5 { meteor_light * stars } else { 0.0 },
        pad: 0.0,
        star_turn: {
            // The slow drift measured in Apple's night sky, one turn an hour, plus the real
            // turning of the sky, which shows when time is sped up.
            let angle = turns(time, 1.0) - sky.star_angle;
            [angle.cos(), angle.sin()]
        },
        glare: glare(time),
    }
}

/// The slow movements of the sun's glare and of what the lens makes of it. Worked out here
/// because every pixel shares them.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Glare {
    /// Cosine and sine of the phases of three sets of rays, then two strengths.
    rays: [f32; 6],
    ray_strength: [f32; 2],
    ghost_sway: [f32; 2],
    core: f32,
    ring_radius: f32,
    ghosts: [f32; 4],
    ring_phase: f32,
    shaft: f32,
    pad: [f32; 2],
}

/// An angle that goes round this many times an hour. Whole numbers only, because the
/// animation clock starts again every hour.
fn turns(time: f32, an_hour: f32) -> f32 {
    time * an_hour * (std::f32::consts::TAU / 3600.0)
}

fn glare(time: f32) -> Glare {
    let wave = |an_hour: f32| turns(time, an_hour).sin();
    let creep = 0.30 * wave(97.0);
    let phases = [0.4 + creep, 1.3 - 0.12 * wave(151.0), 2.1 + 0.20 * wave(113.0)];
    Glare {
        rays: std::array::from_fn(|i| {
            let phase = phases[i / 2];
            if i % 2 == 0 { phase.cos() } else { -phase.sin() }
        }),
        ray_strength: [0.7 + 0.3 * wave(311.0), 0.6 + 0.3 * wave(257.0)],
        ghost_sway: [0.035 * wave(211.0), 0.035 * turns(time, 163.0).cos()],
        core: 0.036 * (1.0 + 0.03 * wave(420.0) + 0.02 * wave(673.0)),
        ring_radius: 0.385 + 0.008 * wave(283.0),
        ghosts: std::array::from_fn(|i| {
            0.7 + 0.3 * (turns(time, 230.0 + 37.0 * i as f32) + 2.1 * i as f32).sin()
        }),
        ring_phase: turns(time, 199.0),
        shaft: 0.055 * wave(180.0).max(0.0),
        pad: [0.0; 2],
    }
}

/// Direction of the sunlight on the moon's face: right, down, towards the viewer.
fn moon_lit(sun: [f32; 3], m: [f32; 3]) -> [f32; 3] {
    let along = dot(sun, m);
    let across: [f32; 3] = std::array::from_fn(|i| sun[i] - along * m[i]);
    // Rightwards seen while facing the moon. Straight overhead that has no meaning, so the
    // screen's own right is used there.
    let length = (m[0] * m[0] + m[2] * m[2]).sqrt();
    let right = if length < 0.05 { [1.0, 0.0, 0.0] } else { [m[2] / length, 0.0, -m[0] / length] };
    let up = [
        m[1] * right[2] - m[2] * right[1],
        m[2] * right[0] - m[0] * right[2],
        m[0] * right[1] - m[1] * right[0],
    ];
    [dot(across, right), -dot(across, up), -along]
}

/// A shooting star now and then: head position, the way back along its tail, brightness.
fn meteor(time: f32) -> ([f32; 4], f32) {
    const EVERY: f32 = 75.0;
    const LASTS: f32 = 0.9;
    let turn = (time / EVERY).floor();
    let random = |n: u32| {
        let mut h = (turn as i32 as u32).wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B);
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    };
    let start = 5.0 + random(1) * (EVERY - 10.0);
    let t = (time - turn * EVERY - start) / LASTS;
    if !(0.0..1.0).contains(&t) {
        return ([0.0; 4], 0.0);
    }
    let side = if random(2) < 0.5 { -1.0 } else { 1.0 };
    let angle = 0.35 + 0.45 * random(3);
    let (dx, dy) = (side * angle.cos(), angle.sin());
    let run = 0.38 * (1.0 - (1.0 - t) * (1.0 - t));
    let tail = 0.16 * smooth(0.0, 0.3, t);
    let (x, y) = (0.15 + 0.7 * random(4), 0.05 + 0.3 * random(5));
    let light = smooth(0.0, 0.15, t) * (1.0 - smooth(0.55, 1.0, t));
    ([x + dx * run * 0.6, y + dy * run, -dx * tail, -dy * tail], light)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astro::celestial;
    use crate::state::Place;

    fn clear(unix: f64, latitude: f64, longitude: f64) -> Paint {
        paint(&celestial(unix, Place { latitude, longitude }), &Conditions::default(), 0.0)
    }

    /// A day played in 40 seconds at 30 frames a second must not show a step anywhere.
    #[test]
    fn a_sped_up_day_has_no_steps() {
        for (latitude, longitude) in
            [(51.5, 0.0), (40.7, -74.0), (-33.9, 151.2), (69.6, 18.9), (1.3, 103.8)]
        {
            for start in [1798700000.0, 1782000000.0, 1790000000.0] {
                let day: Vec<Paint> = (0..1200)
                    .map(|frame| clear(start + frame as f64 * 72.0, latitude, longitude))
                    .collect();
                for (frame, pair) in day.windows(2).enumerate() {
                    let (a, b) = (&pair[0], &pair[1]);
                    let far = |a: &[f32], b: &[f32]| {
                        a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
                    };
                    let at = format!("{latitude} {start} frame {frame}");
                    assert!(far(a.stops.as_flattened(), b.stops.as_flattened()) < 0.03, "sky {at}");
                    assert!(far(&a.direct, &b.direct) < 0.06, "direct light {at}");
                    let strengths = |p: &Paint| {
                        [p.stars, p.sun_disc, p.sun_glow, p.moon_disc, p.moonlight, p.sun_low]
                    };
                    assert!(far(&strengths(a), &strengths(b)) < 0.25, "strengths {at}");
                    if a.sun_disc > 0.0 {
                        assert!(far(&a.sun_pos, &b.sun_pos) < 0.04, "sun {at}");
                    }
                    if a.moon_disc > 0.0 {
                        assert!(far(&a.moon_pos, &b.moon_pos) < 0.04, "moon {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_moon_is_lit_from_the_side_the_sun_is_on() {
        // First quarter over the north, 2027-01-15, evening: lit on the right.
        let p = clear(1800039600.0, 50.0, 0.0);
        assert!(p.moon_lit[0] > 0.6 && p.moon_lit[2].abs() < 0.4, "{:?}", p.moon_lit);
        // The same evening from the south it is lit on the left.
        assert!(clear(1800039600.0, -50.0, 0.0).moon_lit[0] < -0.4);
    }

    #[test]
    fn cloud_hides_the_sun_and_stars() {
        let noon = celestial(1805889600.0, Place { latitude: 50.0, longitude: 0.0 });
        let midnight = celestial(1805932800.0, Place { latitude: 50.0, longitude: 0.0 });
        let overcast = Conditions { cloud_low: 1.0, ..Default::default() };
        assert!(paint(&noon, &Conditions::default(), 0.0).sun_disc > 0.99);
        assert!(paint(&noon, &overcast, 0.0).sun_disc < 0.01);
        assert!(paint(&midnight, &Conditions::default(), 0.0).stars > 0.6);
        assert!(paint(&midnight, &overcast, 0.0).stars < 0.01);
    }

    #[test]
    fn nothing_jumps_when_the_clock_starts_again() {
        let (end, start) = (glare(3599.999), glare(0.0));
        assert!((end.core - start.core).abs() < 1e-3 && (end.shaft - start.shaft).abs() < 1e-3);
        assert!(end.rays.iter().zip(start.rays).all(|(a, b)| (a - b).abs() < 1e-2));
        assert!(end.ghosts.iter().zip(start.ghosts).all(|(a, b)| (a - b).abs() < 1e-2));
    }

    #[test]
    fn matches_the_shader_layout() {
        assert_eq!(size_of::<Paint>(), 17 * 16);
    }
}
