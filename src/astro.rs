//! Where the sun and moon are, to a fraction of a degree: far finer than anyone can see
//! on a wallpaper. Formulas after Meeus, "Astronomical Algorithms", shortened. Owner: stage 2.

use crate::state::{Celestial, Place};

/// A direction in the local sky: x east, y north, z up. Unit length.
type Dir = [f64; 3];

struct Bodies {
    sun: Dir,
    moon: Dir,
    /// Degrees from the sun along the ecliptic, eastward, 0 to 360.
    elongation: f64,
    /// Local sidereal time in radians: how far the stars have turned.
    sidereal: f64,
}

/// The view faces the equator: south from the northern half, north from the southern.
pub fn celestial(unix: f64, place: Place) -> Celestial {
    let b = bodies(unix, place.latitude, place.longitude);
    let facing = if place.latitude < 0.0 { -1.0 } else { 1.0 };
    let view = |d: Dir| [(-facing * d[0]) as f32, d[2] as f32, (-facing * d[1]) as f32];
    let sun_altitude = altitude(b.sun) as f32;
    // The sun is on the midnight side of the sky, which it reaches above the horizon in summer.
    let (sin, cos) = place.latitude.to_radians().sin_cos();
    let midnight_side = b.sun[2] * cos < b.sun[1] * sin;
    let east = b.sun[0] as f32;
    let hour = if midnight_side { 2f32.copysign(east) - east } else { east };
    Celestial {
        sun: view(b.sun),
        sun_altitude,
        scenes: crate::sky::scenes::shares(sun_altitude, hour),
        morning_on_left: place.latitude >= 0.0,
        moon: view(b.moon),
        moon_phase: (b.elongation / 360.0) as f32,
        star_angle: (facing * b.sidereal) as f32,
    }
}

/// The moment in the day from `start` that shows a scene best: when it holds alone, and of
/// those the one with the moon highest.
#[allow(dead_code)] // For the preview.
pub fn moment_of(scene: usize, start: f64, place: Place) -> f64 {
    let score = |unix: f64| {
        let sky = celestial(unix, place);
        10.0 * sky.scenes[scene] + sky.moon[1]
    };
    let times = (0..288).map(|i| start + i as f64 * 300.0);
    times.max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(start)
}

fn dot(a: Dir, b: Dir) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Degrees above the horizon.
fn altitude(d: Dir) -> f64 {
    d[2].clamp(-1.0, 1.0).asin().to_degrees()
}

fn bodies(unix: f64, latitude: f64, longitude: f64) -> Bodies {
    let days = unix / 86400.0 - 10957.5; // since noon on 1 January 2000
    let t = days / 36525.0;
    let sidereal = (280.46061837 + 360.98564736629 * days + longitude).rem_euclid(360.0).to_radians();
    let tilt = (23.4393 - 0.0130 * t).to_radians();
    let lat = latitude.to_radians();

    // Sun.
    let m = (357.5291 + 35999.0503 * t).to_radians();
    let sun_lon = 280.4665 + 36000.7698 * t + 1.9146 * m.sin() + 0.0200 * (2.0 * m).sin();

    // Moon: mean longitude, elongation, anomaly and distance from the node, then the
    // largest periodic terms.
    let l = 218.3165 + 481267.8813 * t;
    let d = (297.8502 + 445267.1115 * t).to_radians();
    let mm = (134.9634 + 477198.8676 * t).to_radians();
    let f = (93.2721 + 483202.0175 * t).to_radians();
    let moon_lon = l + 6.289 * mm.sin() + 1.274 * (2.0 * d - mm).sin() + 0.658 * (2.0 * d).sin()
        + 0.214 * (2.0 * mm).sin()
        - 0.185 * m.sin()
        - 0.114 * (2.0 * f).sin()
        + 0.059 * (2.0 * d - 2.0 * mm).sin()
        + 0.057 * (2.0 * d - m - mm).sin()
        + 0.053 * (2.0 * d + mm).sin()
        + 0.046 * (2.0 * d - m).sin()
        - 0.041 * (m - mm).sin()
        - 0.035 * d.sin()
        - 0.030 * (m + mm).sin();
    let moon_lat = 5.128 * f.sin()
        + 0.281 * (mm + f).sin()
        + 0.278 * (mm - f).sin()
        + 0.173 * (2.0 * d - f).sin()
        + 0.055 * (2.0 * d - mm + f).sin()
        + 0.046 * (2.0 * d - mm - f).sin()
        + 0.033 * (2.0 * d + f).sin();
    let distance = 60.27 - 3.28 * mm.cos() - 0.58 * (2.0 * d - mm).cos() - 0.46 * (2.0 * d).cos();

    let sun = local(sun_lon.to_radians(), 0.0, tilt, sidereal, lat);
    let mut moon = local(moon_lon.to_radians(), moon_lat.to_radians(), tilt, sidereal, lat);
    // The moon is close enough that standing on the surface lowers it by up to a degree.
    moon[2] -= 1.0 / distance;
    let length = dot(moon, moon).sqrt();
    Bodies {
        sun,
        moon: moon.map(|v| v / length),
        elongation: (moon_lon - sun_lon).rem_euclid(360.0),
        sidereal,
    }
}

/// Ecliptic longitude and latitude to a direction in the local sky.
fn local(lon: f64, lat: f64, tilt: f64, sidereal: f64, place: f64) -> Dir {
    let (x, y, z) = (lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
    let (y, z) = (y * tilt.cos() - z * tilt.sin(), y * tilt.sin() + z * tilt.cos());
    // Turn with the Earth: `south` points at the equator overhead, `west` along it.
    let south = x * sidereal.cos() + y * sidereal.sin();
    let west = x * sidereal.sin() - y * sidereal.cos();
    [
        -west,
        z * place.cos() - south * place.sin(),
        z * place.sin() + south * place.cos(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn azimuth(d: Dir) -> f64 {
        d[0].atan2(d[1]).to_degrees().rem_euclid(360.0)
    }

    /// Reference values from the ephem package, without refraction.
    #[test]
    fn matches_an_ephemeris() {
        for (unix, lat, lon, sun, moon) in REFERENCE {
            let b = bodies(unix, lat, lon);
            for (got, (alt, az), limit) in [(b.sun, sun, 0.05), (b.moon, moon, 0.35)] {
                let (alt, az) = (f64::to_radians(alt), f64::to_radians(az));
                let want = [alt.cos() * az.sin(), alt.cos() * az.cos(), alt.sin()];
                let off = dot(got, want).clamp(-1.0, 1.0).acos().to_degrees();
                assert!(off < limit, "{unix} {lat} {lon}: {off} degrees off, at {} {}", altitude(got), azimuth(got));
            }
        }
    }

    #[test]
    fn sun_crosses_the_view_the_right_way() {
        let noon = 1805889600.0; // spring equinox 2027
        for (latitude, left_first) in [(50.0, true), (-50.0, false)] {
            let at = |hours: f64| celestial(noon + hours * 3600.0, Place { latitude, longitude: 0.0 });
            assert_eq!(at(-4.0).sun[0] < at(4.0).sun[0], left_first);
            assert!(at(0.0).sun[1] > at(-4.0).sun[1] && at(0.0).sun[1] > at(4.0).sun[1]);
            assert!(at(0.0).sun[2] > 0.0, "the noon sun is in front");
            assert_eq!(at(0.0).morning_on_left, left_first);
        }
    }

    /// New and full moons of 2027 as published by the US Naval Observatory. A thousandth of
    /// the way round is 42 minutes.
    #[test]
    fn phases_of_the_moon() {
        let phase = |unix| celestial(unix, Place { latitude: 50.0, longitude: 0.0 }).moon_phase;
        for new in [1799353440.0, 1801929360.0, 1807055460.0, 1812138000.0, 1817201100.0, 1822271760.0, 1827372240.0] {
            assert!(phase(new).min(1.0 - phase(new)) < 0.001, "{new}: {}", phase(new));
        }
        for full in [1800620220.0, 1805712240.0, 1810810740.0, 1815925500.0, 1821049380.0, 1828714140.0] {
            assert!((phase(full) - 0.5).abs() < 0.001, "{full}: {}", phase(full));
        }
    }

    /// Minutes after `start` at which something crosses the horizon in the next day. Air bends
    /// the light, and the upper edge counts, so that happens 0.83 degrees below it.
    fn crossings(start: f64, latitude: f64, longitude: f64, moon: bool) -> Vec<i32> {
        let up = |minute: i32| {
            let sky = celestial(start + minute as f64 * 60.0, Place { latitude, longitude });
            (if moon { sky.moon[1] } else { sky.sun[1] }) > -0.0145
        };
        (1..=1440).filter(|&minute| up(minute) != up(minute - 1)).collect()
    }

    #[test]
    fn rises_and_sets_when_the_tables_say() {
        let near = |got: Vec<i32>, want: &[(i32, i32)]| {
            let want: Vec<i32> = want.iter().map(|(hour, minute)| hour * 60 + minute).collect();
            assert!(got.len() == want.len() && got.iter().zip(&want).all(|(a, b)| (a - b).abs() <= 3), "{got:?} {want:?}");
        };
        // Griffith Observatory's tables for 2027, Los Angeles time: 1 January and 15 June,
        // then the moon on 5 and 16 January.
        near(crossings(1798790400.0, 34.119, -118.300, false), &[(6, 58), (16, 54)]);
        near(crossings(1813042800.0, 34.119, -118.300, false), &[(5, 40), (20, 6)]);
        near(crossings(1799136000.0, 34.119, -118.300, true), &[(5, 33), (15, 6)]);
        near(crossings(1800086400.0, 34.119, -118.300, true), &[(0, 51), (11, 32)]);
        // timeanddate.com for Tromso, May 2025: the 1st, and the 20th with the sun up all day.
        near(crossings(1746050400.0, 69.65, 18.96, false), &[(3, 19), (22, 7)]);
        near(crossings(1747692000.0, 69.65, 18.96, false), &[]);
    }

    /// Midday is for the middle of the day: not under a midnight sun, and not for a winter
    /// sun that hardly clears the horizon.
    #[test]
    fn midday_only_at_midday() {
        use crate::sky::scenes::MIDDAY;
        let share = |unix, latitude| celestial(unix, Place { latitude, longitude: 0.0 }).scenes[MIDDAY];
        for latitude in [68.0, 70.0, 78.0, 90.0] {
            for hour in -5..=5 {
                assert_eq!(share(1813536000.0 + hour as f64 * 3600.0, latitude), 0.0, "{latitude} {hour}");
            }
            assert_eq!(share(1813579200.0, latitude), 1.0, "{latitude}");
        }
        for hour in 10..=14 {
            assert_eq!(share(1797811200.0 + hour as f64 * 3600.0, 62.5), 0.0, "{hour}");
        }
    }

    type Case = (f64, f64, f64, (f64, f64), (f64, f64));
    const REFERENCE: [Case; 8] = [
        (1798700000.0, 51.5, -0.1, (-10.537, 114.018), (27.050, 191.497)),
        (1798740000.0, 40.7, -74.0, (24.687, 195.427), (-15.100, 265.580)),
        (1782000000.0, 51.5, -0.1, (-15.063, 359.499), (-4.745, 279.845)),
        (1790000000.0, -33.9, 151.2, (-56.136, 168.695), (33.002, 263.128)),
        (1806000000.0, 69.6, 18.9, (-7.393, 296.540), (-24.894, 87.921)),
        (1814500000.0, 1.3, 103.8, (60.500, 40.941), (62.351, 340.234)),
        (1830000000.0, 35.7, 139.7, (-68.220, 299.144), (-62.550, 286.109)),
        (1767225600.0, -54.8, -68.3, (7.498, 240.162), (3.383, 28.046)),
    ];
}
