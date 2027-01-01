//! The colours and the light of the sky: turns what is up there and the weather into the
//! values the shaders paint with, on the processor, once per frame. Owner: stage 2.

mod cloud_colours;
mod palette;
pub mod scenes;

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
    lens: f32,
    star_turn: [f32; 2],
    glare: Glare,
    beams: f32,
    haze_sun: f32,
    smoke_sun: f32,
    spare: f32,
    beam_phase: [f32; 4],
}

/// Where the moon lands on the screen, as fractions with y down. It keeps its real place,
/// drawn towards the top, and stays continuous below the horizon.
fn moon_place(d: [f32; 3]) -> [f32; 2] {
    const BEND: f32 = 7.0;
    let climb = if d[1] > 0.0 { 1.0 - (-BEND * d[1]).exp() } else { BEND * d[1] };
    [0.5 + 0.34 * d[0], 0.90 - 0.77 * climb]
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

/// How much the weather hides the sun and stars, how far it darkens the sky, how much of it
/// is behind cloud, and how much the colours of closed cloud take over. Only heavy rain and
/// storms are darker than other rain.
fn cover(w: &Conditions) -> (f32, f32, f32, f32) {
    let open = (1.0 - w.cloud_low) * (1.0 - 0.85 * w.cloud_mid) * (1.0 - 0.35 * w.cloud_high);
    let falling = 1.0 - (1.0 - w.rain.max(w.snow)).powi(3);
    let murk = w.thunder.max(w.fog).max(w.haze).max(w.smoke).max(w.dust);
    let hidden = smooth(0.62, 1.0, 1.0 - open).max(0.9 * falling).max(murk).min(1.0);
    let closing = smooth(0.80, 0.98, 1.0 - open).max(smooth(0.0, 0.10, w.rain.max(w.snow))).max(murk).min(1.0);
    (hidden, smooth(0.6, 0.95, w.rain).max(w.thunder), 1.0 - open, closing)
}

/// How much of the stars is left below dry cloud, however thick, by choice and not from Apple.
const STARS_BELOW_CLOUD: f32 = 0.6;

/// How much of the sun shows in a clear or partly cloudy sky, through haze and through smoke,
/// and how much of the moon, before the time of day fades it. Apple shows them in few skies.
/// Recordings have the sun by day when it is clear, partly cloudy, windy or smoky, in haze
/// around midday alone, and nowhere under more cloud, in fog, dust, rain, snow or storms, or
/// with the sun low. The moon is in clear, windy, partly and mostly cloudy skies.
fn shown(sky: &Celestial, w: &Conditions, covered: f32, hidden: f32) -> ([f32; 3], f32, f32) {
    let none = |amount: f32| 1.0 - smooth(0.0, 0.10, amount);
    let dry = none(w.rain.max(w.snow).max(w.thunder));
    let open = dry * none(w.fog.max(w.dust));
    // No recording has it with the sun lower than this, and one without it at 9 degrees.
    let high = smooth(8.0, 12.0, sky.sun_altitude);
    let midday = sky.scenes[scenes::MIDDAY];
    let by_day = sky.scenes[scenes::MORNING] + midday + sky.scenes[scenes::AFTERNOON];
    // Where the air has a sun of its own, the clear one fades out as that one comes in fog.hlsl.
    let behind = |amount: f32| 1.0 - smooth(0.0, 0.75, amount);
    let air = none(w.haze) + (1.0 - none(w.haze)) * midday * behind(w.haze);
    let clear = open * high * air * behind(w.smoke) * (1.0 - smooth(0.50, 0.70, covered));
    let moon = open * none(w.haze.max(w.smoke));
    ([clear, dry * high * midday, dry * high * by_day], moon * (1.0 - hidden), (1.0 - hidden).max(STARS_BELOW_CLOUD * moon))
}

/// How long a picture of this sky can stay up before a new one is worth drawing: smooth
/// for a shooting star, a few frames a second for twinkling and the sun's slow shimmer.
pub fn frame_time(celestial: &Celestial, weather: &Conditions, time: f32) -> Duration {
    let p = paint(celestial, weather, time);
    // Looks a little ahead, so that the slow pace cannot sleep through a shooting star.
    let soon = meteor(time + 0.1, SCREEN).1 > 0.0 || p.meteor_light > 0.0;
    Duration::from_micros(if soon && p.stars > 0.6 {
        16_667
    } else if p.stars > 0.02 || p.sun_disc > 0.02 {
        83_333
    } else {
        1_000_000
    })
}

pub fn paint(sky: &Celestial, weather: &Conditions, time: f32) -> Paint {
    let look = scenes::look(&sky.scenes, sky.morning_on_left, sky.sun_altitude);
    let moon_altitude = sky.moon[1].clamp(-1.0, 1.0).asin().to_degrees();
    let (hidden, heavy, covered, closing) = cover(weather);
    let day = look.day;
    let ([sun_clear, haze_sun, smoke_sun], moon_clear, stars_clear) = shown(sky, weather, covered, hidden);

    let mut stops = look.stops;
    let falls = |amount: f32| (4.0 * amount).min(1.0);
    // By day the sky below drizzle is already that of rain. Not known for night and low sun.
    let drizzle = smooth(0.0, 0.10, weather.rain) * ((day - 0.45) / 0.40).clamp(0.0, 1.0) * (1.0 - falls(weather.snow));
    let wet = falls(weather.rain.max(weather.thunder)).max(drizzle);
    for (stop, closed) in stops.iter_mut().zip(palette::overcast(day, wet, heavy, falls(weather.thunder), falls(weather.snow))) {
        *stop = mix(*stop, closed, closing);
    }

    // How much of the moon is lit, as seen from here.
    let full = 0.5 - 0.5 * dot(sky.sun, sky.moon);
    let moon_up = smooth(-1.5, 4.0, moon_altitude);
    let moonlight = full * full * moon_up * (1.0 - smooth(0.0, 0.5, day)) * moon_clear;

    let [direct, shadow] = cloud_colours::pair(&sky.scenes, sky.sun_altitude, day, weather, heavy, moonlight);
    let stars = look.stars * (1.0 - 0.30 * moonlight) * stars_clear;
    let (meteor, meteor_light) = meteor(time, SCREEN);
    let wander = |an_hour: f32| turns(time, an_hour).sin_cos();
    let ((s1, c1), (s2, c2)) = (wander(70.0), wander(53.0));
    Paint {
        stops: std::array::from_fn(|i| [stops[i][0], stops[i][1], stops[i][2], palette::HEIGHTS[i]]),
        direct,
        day,
        shadow,
        hidden,
        sun_pos: look.sun,
        moon_pos: moon_place(sky.moon),
        sun_color: look.sun_color,
        // It rises and sinks out of sight, and shows once it is near its place.
        sun_disc: smooth(0.55, 1.0, look.disc) * sun_clear,
        moon_lit: moon_lit(sky.sun, sky.moon),
        // No moon by day: Nick's choice. It fades out between sunrise and morning.
        moon_disc: moon_up * moon_clear * (1.0 - 0.62 * day) * (1.0 - smooth(0.45, 0.80, day)),
        sun_glow: look.glow * sun_clear,
        sun_low: look.low,
        moonlight,
        stars,
        meteor,
        meteor_light: if stars > 0.6 { meteor_light * stars } else { 0.0 },
        lens: look.lens * sun_clear,
        star_turn: {
            // The slow drift measured in Apple's night sky, one turn an hour, plus the real
            // turning of the sky.
            let angle = turns(time, 1.0) - sky.star_angle;
            [angle.cos(), angle.sin()]
        },
        glare: glare(time),
        beams: look.beams * sun_clear,
        haze_sun,
        smoke_sun,
        spare: 0.0,
        beam_phase: [c1, s1, c2, -s2],
    }
}

impl Paint {
    /// Fits the sun, moon and shooting star into a picture of this size, in units. The sun and
    /// moon stand over the main monitor, whose place in the picture is `main`; a shooting star
    /// may cross any of it.
    pub fn seen_from(mut self, main: [f32; 4], units: [f32; 2], time: f32) -> Paint {
        for at in [&mut self.sun_pos, &mut self.moon_pos] {
            *at = [main[0] + main[2] * at[0], main[1] + main[3] * at[1]];
        }
        self.meteor = meteor(time, units).0;
        self.glare.middle = [(main[0] + 0.5 * main[2]) * units[0], (main[1] + 0.62 * main[3]) * units[1]];
        self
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
    /// Set by `seen_from`; the lens ghosts lie on a line through it.
    middle: [f32; 2],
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
        core: 0.066 * (1.0 + 0.03 * wave(420.0) + 0.02 * wave(673.0)),
        ring_radius: 0.264 + 0.005 * wave(283.0),
        ghosts: std::array::from_fn(|i| {
            0.7 + 0.3 * (turns(time, 230.0 + 37.0 * i as f32) + 2.1 * i as f32).sin()
        }),
        ring_phase: turns(time, 199.0),
        shaft: 0.055 * wave(180.0).max(0.0),
        middle: [0.0; 2],
    }
}

/// Direction of the sunlight on the moon's face: right, down, towards the viewer.
fn moon_lit(sun: [f32; 3], m: [f32; 3]) -> [f32; 3] {
    let along = dot(sun, m);
    let across: [f32; 3] = std::array::from_fn(|i| sun[i] - along * m[i]);
    // Rightwards seen while facing the moon. A moon that passes nearly overhead would turn over
    // in a moment there, so high up it is taken to stay a little in front of the viewer.
    let high = smooth(0.50, 0.86, m[1]);
    let ahead = m[2] + (m[2].max(0.15) - m[2]) * high;
    let tilt = m[0] * (ahead - m[2]);
    let right = [ahead - tilt * m[0], -tilt * m[1], -m[0] - tilt * m[2]];
    let length = dot(right, right).sqrt().max(1e-6);
    let right = right.map(|v| v / length);
    let up = [
        m[1] * right[2] - m[2] * right[1],
        m[2] * right[0] - m[0] * right[2],
        m[0] * right[1] - m[1] * right[0],
    ];
    [dot(across, right), -dot(across, up), -along]
}

/// Seconds until the next shooting star.
#[allow(dead_code)] // For the preview.
pub fn next_meteor(time: f32) -> f32 {
    (0..6000).map(|i| i as f32 * 0.1).find(|t| meteor((time + t) % 3600.0, SCREEN).1 > 0.0).unwrap_or(0.0)
}

/// An ordinary picture, in units, where the size does not matter yet.
const SCREEN: [f32; 2] = [16.0 / 9.0, 1.0];

/// A shooting star now and then: head position, the way back along its tail, brightness.
fn meteor(time: f32, units: [f32; 2]) -> ([f32; 4], f32) {
    // A few minutes apart, at no fixed beat. A whole number of them fits the clock's hour.
    const EVERY: f32 = 150.0;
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
    ([x + dx * run / units[0], y + dy * run / units[1], -dx * tail, -dy * tail], light)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astro::celestial;
    use crate::state::Place;

    fn clear(unix: f64, latitude: f64, longitude: f64) -> Paint {
        paint(&celestial(unix, Place { latitude, longitude }), &Conditions::default(), 0.0)
    }

    /// Nothing may change visibly from one second to the next, anywhere, in any season.
    #[test]
    fn scenes_change_smoothly() {
        for (latitude, longitude) in
            [(51.5, 0.0), (40.7, -74.0), (-33.9, 151.2), (69.6, 18.9), (1.3, 103.8), (62.5, 17.0), (78.2, 180.0), (-90.0, 0.0),
             (90.0, 0.0), (66.5, -180.0), (-66.5, 0.0), (57.0, 0.0), (0.0, 0.0), (23.4, 0.0)]
        {
            for start in [1798700000.0, 1782000000.0, 1790000000.0, 1777000000.0] {
                let day: Vec<Paint> = (0..4320)
                    .map(|step| clear(start + step as f64 * 20.0, latitude, longitude))
                    .collect();
                for (step, pair) in day.windows(2).enumerate() {
                    let (a, b) = (&pair[0], &pair[1]);
                    let far = |a: &[f32], b: &[f32]| {
                        a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) / 20.0
                    };
                    let at = format!("{latitude} {start} step {step}");
                    assert!(far(a.stops.as_flattened(), b.stops.as_flattened()) < 0.0015, "sky {at}");
                    assert!(far(&a.direct, &b.direct) < 0.002, "direct light {at}");
                    let strengths = |p: &Paint| {
                        [p.stars, p.sun_disc, p.sun_glow, p.moon_disc, p.moonlight, p.sun_low, p.beams, p.lens, p.haze_sun, p.smoke_sun]
                    };
                    assert!(far(&strengths(a), &strengths(b)) < 0.008, "strengths {at}");
                    assert!(far(&a.sun_pos, &b.sun_pos) < 0.004, "sun {at}");
                }
            }
        }
    }

    /// Clocks can be decades out, and the preview shows every scene even where it never comes.
    #[test]
    fn any_place_and_any_clock_gives_a_sky() {
        let finite = |p: &Paint| {
            // Everything in it is an f32.
            let floats = unsafe { std::slice::from_raw_parts(p as *const Paint as *const f32, size_of::<Paint>() / 4) };
            floats.iter().all(|v| v.is_finite() && v.abs() < 100.0)
        };
        // 1970, 1980, leap day 2028, both sides of New Year 2027, 2038, 2100 and 9999.
        let clocks = [0.0, 315532800.0, 1835395200.0, 1798761599.0, 1798761600.0, 2147483648.0, 4102444800.0, 253402300799.0];
        for latitude in [-90.0, -89.99, -66.5, 0.0, 66.5, 89.99, 90.0] {
            for longitude in [-180.0, 0.0, 180.0] {
                for unix in clocks {
                    let p = clear(unix, latitude, longitude);
                    assert!(finite(&p), "{latitude} {longitude} {unix}: {p:?}");
                }
                for scene in 0..scenes::COUNT {
                    let unix = crate::astro::moment_of(scene, 1798761600.0, Place { latitude, longitude });
                    assert!((1798761600.0..1798848000.0).contains(&unix));
                }
            }
        }
    }

    /// The same sky from either side of the date line, and no step at New Year or on a leap day.
    #[test]
    fn no_seam_at_the_date_line_or_in_the_calendar() {
        let far = |a: Paint, b: Paint| {
            a.stops.as_flattened().iter().zip(b.stops.as_flattened()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
        };
        for hour in 0..24 {
            let unix = 1798700000.0 + hour as f64 * 3600.0;
            assert!(far(clear(unix, 52.0, 180.0), clear(unix, 52.0, -180.0)) < 1e-4, "{hour}");
        }
        for midnight in [1798761600.0, 1835395200.0, 1835481600.0] {
            for longitude in (-180..=180).step_by(15) {
                let longitude = longitude as f64;
                assert!(far(clear(midnight - 0.5, 52.0, longitude), clear(midnight + 0.5, 52.0, longitude)) < 0.002);
            }
        }
    }

    /// The bottom of the sky goes pale before sunset, not after sunrise, and whatever the cloud.
    #[test]
    fn only_the_evening_goes_pale() {
        let partly = Conditions { cloud_low: 0.35, cloud_mid: 0.1, cloud_high: 0.2, ..Default::default() };
        let mostly = Conditions { cloud_low: 0.6, cloud_mid: 0.4, cloud_high: 0.3, ..Default::default() };
        let place = Place { latitude: 40.0, longitude: 0.0 };
        let stops = |hours: f64, w: &Conditions| paint(&celestial(1805889600.0 + hours * 3600.0, place), w, 0.0).stops;
        // Five hours either side of noon at the spring equinox, the sun is 11 degrees up.
        assert!(stops(5.0, &partly)[3][0] > stops(-5.0, &partly)[3][0] + 0.1);
        for hours in [-5.0, -3.0, 0.0, 3.0, 5.0] {
            let clear = stops(hours, &Conditions::default());
            assert_eq!(clear, stops(hours, &partly), "{hours}");
            assert_eq!(clear, stops(hours, &mostly), "{hours}");
        }
    }

    /// Each scene has to hold for most of its time, and every one has to come round.
    #[test]
    fn every_scene_has_its_moment() {
        // Further from the equator, a winter sun may be too low for some.
        for latitude in [-34.0, 1.3, 40.0] {
            let place = Place { latitude, longitude: 0.0 };
            for start in [1798675200.0, 1782000000.0] {
                for scene in 0..scenes::COUNT {
                    let unix = crate::astro::moment_of(scene, start, place);
                    let share = crate::astro::celestial(unix, place).scenes[scene];
                    assert!(share > 0.95, "{latitude} {start} {}: {share}", scenes::NAMES[scene]);
                }
            }
        }
    }

    #[test]
    fn no_moon_by_day() {
        let mut sky = crate::astro::celestial(1782014400.0, Place { latitude: 40.0, longitude: -75.0 });
        sky.moon = [0.3, 0.8, 0.52];
        for scene in 0..scenes::COUNT {
            sky.scenes = std::array::from_fn(|i| (i == scene) as u8 as f32);
            let shown = paint(&sky, &Conditions::default(), 0.0).moon_disc > 0.0;
            assert_eq!(shown, !(scenes::MORNING..=scenes::GOLDEN).contains(&scene), "{}", scenes::NAMES[scene]);
        }
    }

    /// The skies in which Apple's recordings have a sun or a moon, and no others.
    #[test]
    fn sun_and_moon_only_where_apple_has_them() {
        let mut sky = celestial(1782014400.0, Place { latitude: 40.0, longitude: -75.0 });
        sky.moon = [0.3, 0.8, 0.52];
        for (name, weather) in crate::weather::presets() {
            let w = weather;
            for scene in 0..scenes::COUNT {
                sky.scenes = std::array::from_fn(|i| (i == scene) as u8 as f32);
                sky.sun_altitude = if (scenes::MORNING..=scenes::AFTERNOON).contains(&scene) { 40.0 } else { 4.0 };
                let p = paint(&sky, &w, 0.0);
                let by_day = (scenes::MORNING..=scenes::AFTERNOON).contains(&scene);
                let sun = p.sun_disc.max(p.sun_glow).max(p.lens).max(p.beams) > 0.02;
                let sunny = ["Clear", "Mostly clear", "Partly cloudy"].contains(&name);
                assert_eq!(sun, by_day && sunny, "sun: {name} {}", scenes::NAMES[scene]);
                let through = (w.haze > 0.1 && p.haze_sun > 0.02) || (w.smoke > 0.1 && p.smoke_sun > 0.02);
                let expected = (name == "Smoke" && by_day) || (name == "Haze" && scene == scenes::MIDDAY);
                assert_eq!(through, expected, "sun in the air: {name} {}", scenes::NAMES[scene]);
                if scene == scenes::NIGHT {
                    let moonlit = sunny || ["Mostly cloudy", "Windy"].contains(&name);
                    assert_eq!(p.moon_disc > 0.02, moonlit, "moon: {name}");
                }
            }
            // An hour or so before sunset it has gone.
            sky.sun_altitude = 7.5;
            let p = paint(&sky, &w, 0.0);
            assert_eq!([p.sun_disc, p.sun_glow, p.haze_sun, p.smoke_sun], [0.0; 4], "{name}");
        }
    }

    #[test]
    fn scenes_hold() {
        let place = Place { latitude: 40.0, longitude: 0.0 };
        for start in [1782000000.0, 1789992000.0, 1798243200.0] {
            let mut held = [0; scenes::COUNT];
            for minute in 0..1440 {
                let s = celestial(start + minute as f64 * 60.0, place).scenes;
                if let Some(i) = s.iter().position(|&v| v > 0.999) {
                    held[i] += 1;
                }
            }
            assert!(held.iter().sum::<i32>() > 1200, "{held:?}");
            assert!(held.iter().all(|&minutes| minutes >= 12), "{held:?}");
        }
    }

    #[test]
    fn a_shooting_star_every_few_minutes() {
        let mut seen = 0;
        let mut before = false;
        for tenth in 0..36000 {
            let now = meteor(tenth as f32 * 0.1, SCREEN).1 > 0.0;
            seen += (now && !before) as i32;
            before = now;
        }
        assert_eq!(seen, 24, "in an hour");
        assert!(next_meteor(0.0) > 0.0 && next_meteor(3599.0) < 300.0);
    }

    #[test]
    fn draws_only_as_often_as_the_sky_needs() {
        let mut sky = celestial(1805889600.0, Place { latitude: 50.0, longitude: 0.0 });
        assert!(sky.sun_altitude > 12.0);
        let star = next_meteor(0.0);
        for (scene, quiet, falling) in [
            (scenes::NIGHT, 83, 16), (scenes::DUSK, 83, 83), (scenes::MIDDAY, 83, 83), (scenes::GOLDEN, 1000, 1000),
        ] {
            sky.scenes = std::array::from_fn(|i| (i == scene) as u8 as f32);
            sky.moon = [0.0, -1.0, 0.0];
            let pace = |time| frame_time(&sky, &Conditions::default(), time).as_millis();
            assert_eq!(pace(0.0), quiet, "{}", scenes::NAMES[scene]);
            // From just before a shooting star until it has gone.
            for tenth in 0..9 {
                assert_eq!(pace(star + tenth as f32 * 0.1), falling, "{} {tenth}", scenes::NAMES[scene]);
            }
            assert_eq!(pace(star + 1.1), quiet);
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

    /// A moon that goes through the zenith turns there, but takes its time.
    #[test]
    fn the_moon_turns_slowly_overhead() {
        let mut highest = 0.0f32;
        for (latitude, longitude) in [(21.3, -157.8), (25.8, -80.2), (1.3, 103.8), (-12.0, -77.0)] {
            let mut before = [0.0; 3];
            for step in 0..30 * 1440 {
                let sky = celestial(1798761600.0 + step as f64 * 60.0, Place { latitude, longitude });
                let lit = moon_lit(sky.sun, sky.moon);
                assert!((dot(lit, lit) - 1.0).abs() < 1e-3);
                let far = lit.iter().zip(before).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                if step > 0 && sky.moon[1] > 0.0 {
                    assert!(far < 0.05, "{latitude} minute {step}: {before:?} {lit:?}");
                }
                highest = highest.max(sky.moon[1]);
                before = lit;
            }
        }
        assert!(highest > 0.999);
    }

    #[test]
    fn cloud_hides_the_sun_and_rain_the_stars() {
        let noon = celestial(1805889600.0, Place { latitude: 50.0, longitude: 0.0 });
        let midnight = celestial(1805932800.0, Place { latitude: 50.0, longitude: 0.0 });
        let overcast = Conditions { cloud_low: 1.0, ..Default::default() };
        assert!(paint(&noon, &Conditions::default(), 0.0).sun_disc > 0.99);
        assert!(paint(&noon, &overcast, 0.0).sun_disc < 0.01);
        assert!(paint(&midnight, &Conditions::default(), 0.0).stars > 0.6);
        let below_cloud = paint(&midnight, &overcast, 0.0);
        assert!(below_cloud.stars > 0.35 && below_cloud.meteor_light == 0.0);
        let rain = Conditions { rain: 0.5, ..overcast };
        assert!(paint(&midnight, &rain, 0.0).stars < 0.2);
    }

    #[test]
    fn only_stars_and_the_sun_need_more_than_a_frame_a_second() {
        let mut sky = celestial(0.0, Place { latitude: 40.0, longitude: 0.0 });
        sky.sun_altitude = 40.0;
        for scene in 0..scenes::COUNT {
            sky.scenes = std::array::from_fn(|i| (i == scene) as u8 as f32);
            let calm = frame_time(&sky, &Conditions::default(), 0.0) >= Duration::from_secs(1);
            let expected = [scenes::SUNRISE, scenes::GOLDEN, scenes::SUNSET].contains(&scene);
            assert_eq!(calm, expected, "{}", scenes::NAMES[scene]);
        }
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
        assert_eq!(size_of::<Paint>(), 19 * 16);
    }
}
