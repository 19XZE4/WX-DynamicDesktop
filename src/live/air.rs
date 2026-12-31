//! What hangs in the air: fog, haze, smoke or dust, worked out from the forecast and from
//! the air quality forecast. Owner: see PARTS.md.

use serde_json::Value;

use crate::state::Place;

pub const HOST: &str = "air-quality-api.open-meteo.com";

/// Goes behind "/v1/air-quality".
pub fn query(place: &Place) -> String {
    format!(
        "?latitude={:.2}&longitude={:.2}&timeformat=unixtime&forecast_days=7\
         &hourly=pm10,pm2_5,dust",
        place.latitude, place.longitude
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Air {
    pub fog: f32,
    pub haze: f32,
    pub smoke: f32,
    pub dust: f32,
}

/// One value of the air quality forecast, saved as `air` inside the weather forecast. Its
/// hours need not start where the weather's do.
pub fn reading(forecast: &Value, name: &str, unix: f64) -> Option<f32> {
    let hourly = &forecast["air"]["hourly"];
    let hour = (unix - hourly["time"][0].as_f64()?) / 3600.0;
    if hour < 0.0 || hourly["time"][hour as usize].as_f64() != Some(unix) {
        return None;
    }
    hourly[name][hour as usize].as_f64().map(|v| v as f32)
}

/// 0 at `from`, 1 at `to`, by ratio: twice as much always counts the same.
fn between(value: f32, from: f32, to: f32) -> f32 {
    ((value.max(0.1) / from).ln() / (to / from).ln()).clamp(0.0, 1.0)
}

/// Amounts below this can't be seen, but would still cost graphics work, and come and go
/// with every new forecast.
const LEAST: f32 = 0.1;

/// `falling` is the strength of the rain or snow. The limits for particles, in millionths
/// of a gram per cubic metre, follow the steps of the US air quality index: 35 is where
/// the air gets unhealthy for some, 125 where it is very unhealthy for everybody.
pub fn air(get: &dyn Fn(&str) -> Option<f32>, code: u32, falling: f32) -> Air {
    // Models mark a missing value in many ways: -999, 9999, or simply 0.
    let within = |name: &str, least: f32, most: f32| get(name).filter(|v| (least..=most).contains(v));
    let murk = within("visibility", 1.0, 1e6).map_or(0.0, |metres| 1.0 - between(metres, 200.0, 5000.0));
    // Fog is damp and haze is dry. Without a reading, call it fog.
    let damp = within("relative_humidity_2m", 1.0, 110.0).map_or(1.0, |h| ((h - 78.0) / 12.0).clamp(0.0, 1.0));
    // Rain and snow hide the distance too, and wash the air clean.
    let dry = 1.0 - (falling / 0.15).min(1.0);

    let mut fog = murk * damp * dry;
    if matches!(code, 45 | 48) {
        fog = murk.max(0.66);   // 0.6 or more after LEAST below
    }
    // The worst dust storms reach about 10,000.
    let particles = |name: &str| within(name, 0.0, 30_000.0).filter(|&v| v != 9999.0);
    let dust = particles("dust").unwrap_or(0.0);
    let fine = particles("pm2_5").unwrap_or(0.0);
    // Dust storms raise the fine particles as well; smoke is nearly all fine ones.
    let share = fine / particles("pm10").unwrap_or(fine).max(1.0);
    let smoky = ((share - 0.5) / 0.2).clamp(0.0, 1.0);
    let dust = between(dust, 150.0, 500.0) * dry;
    let smoke = between(fine, 90.0, 180.0) * smoky * dry;
    let haze = (murk * (1.0 - damp)).max(between(fine, 35.0, 90.0)) * dry;

    // Each takes only the room that the ones before it leave.
    let mut room = 1.0;
    let mut take = |amount: f32| {
        let part = amount * room;
        room -= part;
        part
    };
    let air = Air { fog: take(fog), dust: take(dust), smoke: take(smoke), haze: take(haze) };
    // Counted from there, so that nothing appears at once.
    let total = air.fog + air.dust + air.smoke + air.haze;
    let seen = ((total - LEAST) / (1.0 - LEAST)).max(0.0) / total.max(LEAST);
    Air { fog: air.fog * seen, haze: air.haze * seen, smoke: air.smoke * seen, dust: air.dust * seen }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with(values: &[(&str, f32)], code: u32, falling: f32) -> Air {
        let get = |name: &str| values.iter().find(|v| v.0 == name).map(|v| v.1);
        air(&get, code, falling)
    }

    #[test]
    fn tells_them_apart() {
        let near = ("visibility", 800.0);
        let clean = with(&[("visibility", 24000.0), ("pm2_5", 8.0), ("pm10", 14.0), ("dust", 5.0)], 0, 0.0);
        assert_eq!(clean, Air::default());
        let fog = with(&[near, ("relative_humidity_2m", 98.0)], 3, 0.0);
        assert!(fog.fog > 0.5 && fog.haze == 0.0, "{fog:?}");
        let haze = with(&[near, ("relative_humidity_2m", 50.0)], 0, 0.0);
        assert!(haze.haze > 0.5 && haze.fog == 0.0, "{haze:?}");
        let smoke = with(&[("pm2_5", 200.0), ("pm10", 230.0), ("dust", 2.0)], 0, 0.0);
        assert!(smoke.smoke > 0.9 && smoke.haze < 0.1, "{smoke:?}");
        let dust = with(&[("pm2_5", 200.0), ("pm10", 900.0), ("dust", 700.0)], 0, 0.0);
        assert!(dust.dust > 0.9 && dust.smoke == 0.0, "{dust:?}");
    }

    #[test]
    fn rain_is_not_fog() {
        let values = [("visibility", 1500.0), ("relative_humidity_2m", 97.0), ("pm2_5", 80.0)];
        assert_eq!(with(&values, 65, 0.6), Air::default());
        assert!(with(&values, 45, 0.0).fog >= 0.6);
    }

    #[test]
    fn impossible_values_are_no_weather() {
        for bad in [-999.0, -1.0, 9999.0, 1e30, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            let names = ["pm10", "pm2_5", "dust", "relative_humidity_2m"];
            let mut values = names.map(|name| (name, bad)).to_vec();
            values.push(("visibility", 24000.0));
            assert_eq!(with(&values, 0, 0.0), Air::default(), "{bad}");
        }
        for bad in [-999.0, 0.0, f32::NAN, f32::INFINITY] {
            assert_eq!(with(&[("visibility", bad)], 3, 0.0), Air::default(), "{bad}");
        }
        assert!(with(&[("visibility", -999.0)], 45, 0.0).fog > 0.5, "the code still says fog");
    }

    /// Nothing may jump when a value moves a little across one of the limits.
    #[test]
    fn no_sudden_changes() {
        let all = |visibility: f32, humid: f32, fine: f32, coarse: f32, dust: f32| {
            let a = with(&[("visibility", visibility), ("relative_humidity_2m", humid), ("pm2_5", fine),
                ("pm10", coarse), ("dust", dust)], 0, 0.0);
            let total = a.fog + a.haze + a.smoke + a.dust;
            assert!((0.0..=1.001).contains(&total), "{a:?}");
            [a.fog, a.haze, a.smoke, a.dust]
        };
        let sweeps: [&dyn Fn(f32) -> [f32; 4]; 5] = [
            &|t| all(50.0 * 1000f32.powf(t), 85.0, 0.0, 0.0, 0.0),
            &|t| all(900.0, 100.0 * t.max(0.02), 50.0, 60.0, 0.0),
            &|t| all(24000.0, 50.0, 400.0 * t, 420.0 * t, 0.0),
            &|t| all(24000.0, 50.0, 200.0, 200.0 + 400.0 * t, 0.0),
            &|t| all(24000.0, 50.0, 150.0, 300.0, 900.0 * t),
        ];
        for (n, sweep) in sweeps.iter().enumerate() {
            for i in 0..1000 {
                let (a, b) = (sweep(i as f32 / 1000.0), sweep((i + 1) as f32 / 1000.0));
                let most = a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(most < 0.02, "sweep {n} at {i}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn finds_the_hour() {
        let saved = json!({ "air": { "hourly": { "time": [7200, 10800], "dust": [1, null] } } });
        assert_eq!(reading(&saved, "dust", 7200.0), Some(1.0));
        assert_eq!(reading(&saved, "dust", 10800.0), None);
        assert_eq!(reading(&saved, "dust", 3600.0), None);
        assert_eq!(reading(&json!({}), "dust", 0.0), None);
    }
}
