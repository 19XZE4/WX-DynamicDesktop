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
    Celestial {
        sun: view(b.sun),
        sun_altitude,
        scenes: crate::sky::scenes::shares(sun_altitude, b.sun[0] as f32),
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

    #[test]
    fn phases_of_the_moon() {
        let phase = |unix| celestial(unix, Place { latitude: 50.0, longitude: 0.0 }).moon_phase;
        assert!((phase(1800620220.0) - 0.5).abs() < 0.01); // full 2027-01-22 12:17 UTC
        assert!((phase(1799353440.0) + 0.5).fract() - 0.5 < 0.01); // new 2027-01-07 20:24 UTC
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
