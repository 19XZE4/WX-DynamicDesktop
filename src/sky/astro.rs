//! Where the sun and moon are, to a fraction of a degree: far finer than anyone can see
//! on a wallpaper. Formulas after Meeus, "Astronomical Algorithms", shortened.

/// A direction in the local sky: x east, y north, z up. Unit length.
pub type Dir = [f64; 3];

#[derive(Clone, Copy, Debug)]
pub struct Bodies {
    pub sun: Dir,
    pub moon: Dir,
    /// Local sidereal time in radians: how far the stars have turned.
    pub sidereal: f64,
}

pub fn dot(a: Dir, b: Dir) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Degrees above the horizon.
pub fn altitude(d: Dir) -> f64 {
    d[2].clamp(-1.0, 1.0).asin().to_degrees()
}

pub fn bodies(unix: f64, latitude: f64, longitude: f64) -> Bodies {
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
    Bodies { sun, moon: moon.map(|v| v / length), sidereal }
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

    type Case = (f64, f64, f64, (f64, f64), (f64, f64));
    include!("reference.in");
}
