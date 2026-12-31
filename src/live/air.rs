//! What hangs in the air: fog, haze, smoke or dust, worked out from the forecast and from
//! the air quality forecast. Owner: see PARTS.md.

use serde_json::Value;

use crate::state::Place;

pub const HOST: &str = "air-quality-api.open-meteo.com";

pub fn path(place: &Place) -> String {
    format!(
        "/v1/air-quality?latitude={:.2}&longitude={:.2}&timeformat=unixtime&forecast_days=7\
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
    if hour < 0.0 {
        return None;
    }
    hourly[name][hour as usize].as_f64().map(|v| v as f32)
}

/// 0 at `from`, 1 at `to`, by ratio: twice as much always counts the same.
fn between(value: f32, from: f32, to: f32) -> f32 {
    ((value.max(0.1) / from).ln() / (to / from).ln()).clamp(0.0, 1.0)
}

/// `falling` is the strength of the rain or snow. The limits for particles, in millionths
/// of a gram per cubic metre, follow the steps of the US air quality index: 35 is where
/// the air gets unhealthy for some, 125 where it is very unhealthy for everybody.
pub fn air(get: &dyn Fn(&str) -> Option<f32>, code: u32, falling: f32) -> Air {
    let murk = get("visibility").map_or(0.0, |metres| 1.0 - between(metres, 200.0, 5000.0));
    // Fog is damp and haze is dry. Without a reading, call it fog.
    let damp = get("relative_humidity_2m").map_or(1.0, |h| ((h - 78.0) / 12.0).clamp(0.0, 1.0));
    // Rain and snow hide the distance too, and wash the air clean.
    let dry = 1.0 - (falling / 0.15).min(1.0);

    let mut fog = murk * damp * dry;
    if matches!(code, 45 | 48) {
        fog = murk.max(0.6);
    }
    let dust = get("dust").unwrap_or(0.0);
    let fine = get("pm2_5").unwrap_or(0.0);
    // Dust storms raise the fine particles as well; smoke is nearly all fine ones.
    let smoky = fine / get("pm10").unwrap_or(fine).max(1.0) > 0.6;
    let dust = between(dust, 150.0, 500.0) * dry;
    let smoke = if smoky { between(fine, 90.0, 180.0) * dry } else { 0.0 };
    let haze = (murk * (1.0 - damp)).max(between(fine, 35.0, 90.0)) * dry;

    // Each takes only the room that the ones before it leave.
    let mut room = 1.0;
    let mut take = |amount: f32| {
        let part = amount * room;
        room -= part;
        part
    };
    Air { fog: take(fog), dust: take(dust), smoke: take(smoke), haze: take(haze) }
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
    fn finds_the_hour() {
        let saved = json!({ "air": { "hourly": { "time": [7200, 10800], "dust": [1, null] } } });
        assert_eq!(reading(&saved, "dust", 7200.0), Some(1.0));
        assert_eq!(reading(&saved, "dust", 10800.0), None);
        assert_eq!(reading(&saved, "dust", 3600.0), None);
        assert_eq!(reading(&json!({}), "dust", 0.0), None);
    }
}
