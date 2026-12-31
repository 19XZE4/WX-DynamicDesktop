//! The forecast itself: asking for it, reading it, and working out the weather at any moment.

use serde_json::Value;

use super::air;
use crate::state::{Conditions, Place};

pub const HOST: &str = "api.open-meteo.com";
const HOUR: f64 = 3600.0;

pub fn path(place: &Place) -> String {
    format!(
        "/v1/forecast?latitude={:.2}&longitude={:.2}&timeformat=unixtime&forecast_days=7\
         &wind_speed_unit=ms&hourly=weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,\
         cloud_cover_high,rain,showers,snowfall,visibility,relative_humidity_2m,wind_speed_10m,wind_direction_10m",
        place.latitude, place.longitude
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    start: f64,
    /// Clouds, fog and wind are as they are on the hour; rain, snow and thunder describe
    /// the hour that led up to it.
    hours: Vec<Conditions>,
}

impl Forecast {
    pub fn parse(json: &Value) -> Result<Forecast, String> {
        let hourly = &json["hourly"];
        let times = hourly["time"].as_array().ok_or("no hourly times in the forecast")?;
        let start = times.first().and_then(Value::as_f64).ok_or("the forecast is empty")?;
        for (i, time) in times.iter().enumerate() {
            if time.as_f64() != Some(start + i as f64 * HOUR) {
                return Err("the forecast hours are not in order".into());
            }
        }
        if !hourly["weather_code"].is_array() {
            return Err("no weather in the forecast".into());
        }
        let hours = (0..times.len())
            .map(|i| {
                // Some models leave gaps, which arrive as null.
                let get = |name: &str| match name {
                    "pm10" | "pm2_5" | "dust" => air::reading(json, name, start + i as f64 * HOUR),
                    _ => hourly[name][i].as_f64().map(|v| v as f32),
                };
                hour(&get)
            })
            .collect();
        Ok(Forecast { start, hours })
    }

    /// The weather at a moment, or None once the forecast has run out.
    pub fn at(&self, unix: f64) -> Option<Conditions> {
        let last = self.start + (self.hours.len() - 1) as f64 * HOUR;
        if unix < self.start - HOUR || unix > last {
            return None;
        }
        let sky = self.between(unix);
        // An hour's total belongs to the middle of that hour, not its end.
        let falling = self.between(unix + HOUR / 2.0);
        // Clouds and rain can disagree within the hour; rain never falls from a clear sky.
        let cover = (falling.rain.max(falling.snow) / 0.15).min(1.0) * 0.7;
        Some(Conditions {
            cloud_low: sky.cloud_low.max(cover),
            rain: falling.rain,
            snow: falling.snow,
            thunder: falling.thunder,
            ..sky
        })
    }

    fn between(&self, unix: f64) -> Conditions {
        let end = self.hours.len() - 1;
        let at = ((unix - self.start) / HOUR).clamp(0.0, end as f64);
        let i = at as usize;
        self.hours[i].mix(&self.hours[(i + 1).min(end)], at.fract() as f32)
    }
}

/// An amount in mm per hour as 0 to 1. Rises quickly at first, as it looks to the eye:
/// half a millimetre more matters in drizzle and is lost in a downpour.
fn strength(amount: f32, scale: f32, most: f32) -> f32 {
    ((amount / scale).ln_1p() / (most / scale).ln_1p()).min(1.0)
}

fn hour(get: &dyn Fn(&str) -> Option<f32>) -> Conditions {
    let code = get("weather_code").unwrap_or(0.0) as u32;
    let total = get("cloud_cover");
    let cover = |name| (get(name).or(total).unwrap_or(0.0) / 100.0).clamp(0.0, 1.0);

    let mut rain = (get("rain").unwrap_or(0.0) + get("showers").unwrap_or(0.0)).max(0.0);
    // Snowfall is given as cm of fresh snow; 7 cm of it is 10 mm of water.
    let mut snow = (get("snowfall").unwrap_or(0.0) * 10.0 / 7.0).max(0.0);
    // Amounts are rounded, so the lightest rain and snow can read as none at all.
    if matches!(code, 51..=67 | 80..=82) && rain + snow < 0.1 {
        rain = 0.1;
    }
    if matches!(code, 71..=77 | 85..=86) && snow < 0.1 {
        snow = 0.1;
    }

    let (rain, snow) = (strength(rain, 0.5, 12.0), strength(snow, 0.2, 4.0));
    let air = air::air(get, code, rain.max(snow));

    Conditions {
        cloud_low: cover("cloud_cover_low"),
        cloud_mid: cover("cloud_cover_mid"),
        cloud_high: cover("cloud_cover_high"),
        fog: air.fog,
        haze: air.haze,
        smoke: air.smoke,
        dust: air.dust,
        rain,
        snow,
        thunder: match code {
            95 | 96 => 0.7,
            97 | 99 => 1.0,
            _ => 0.0,
        },
        wind_speed: get("wind_speed_10m").unwrap_or(0.0).max(0.0),
        wind_from: get("wind_direction_10m").unwrap_or(270.0).rem_euclid(360.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(hourly: Value) -> Forecast {
        Forecast::parse(&json!({ "hourly": hourly })).unwrap()
    }

    #[test]
    fn reads_a_real_reply() {
        let json = serde_json::from_str(include_str!("testdata/forecast.json")).unwrap();
        let forecast = Forecast::parse(&json).unwrap();
        // 02:00: 1.6 mm fell in the hour before, so half past one is the middle of that rain.
        let wet = forecast.at(forecast.start + 1.5 * HOUR).unwrap();
        assert!((wet.rain - strength(1.6, 0.5, 12.0)).abs() < 0.01, "{wet:?}");
        assert!((wet.wind_speed - 5.5).abs() < 0.1 && (232.0..234.0).contains(&wet.wind_from), "{wet:?}");
        let clear = forecast.at(forecast.start + 8.0 * HOUR).unwrap();
        assert_eq!((clear.cloud_low, clear.cloud_high, clear.rain), (0.0, 0.0, 0.0));
    }

    #[test]
    fn never_jumps() {
        let json = serde_json::from_str(include_str!("testdata/forecast.json")).unwrap();
        let forecast = Forecast::parse(&json).unwrap();
        let mut before = forecast.at(forecast.start).unwrap();
        for minute in 1..47 * 60 {
            let now = forecast.at(forecast.start + minute as f64 * 60.0).unwrap();
            assert!((now.cloud_low - before.cloud_low).abs() < 0.08, "minute {minute}");
            assert!((now.rain - before.rain).abs() < 0.05, "minute {minute}");
            assert!((now.fog - before.fog).abs() < 0.03, "minute {minute}");
            before = now;
        }
    }

    #[test]
    fn runs_out() {
        let forecast = made(json!({ "time": [0, 3600, 7200], "weather_code": [0, 0, 0] }));
        assert!(forecast.at(7200.0).is_some());
        assert!(forecast.at(7201.0).is_none());
        assert!(forecast.at(-90_000.0).is_none());
    }

    #[test]
    fn fills_gaps() {
        let forecast = made(json!({
            "time": [0, 3600], "weather_code": [55, 71], "cloud_cover": [80, 80],
            "cloud_cover_low": [null, null], "visibility": [null, null],
        }));
        let start = forecast.at(-1800.0).unwrap();
        assert_eq!((start.cloud_low, start.snow, start.fog), (0.8, 0.0, 0.0));
        assert!(start.rain > 0.05);
        let end = forecast.at(3600.0).unwrap();
        assert!(end.rain == 0.0 && end.snow > 0.05);
    }

    #[test]
    fn storms_and_fog() {
        let forecast = made(json!({
            "time": [0, 3600], "weather_code": [45, 97], "visibility": [200, 30000],
        }));
        assert_eq!(forecast.at(0.0).unwrap().fog, 1.0);
        let storm = forecast.at(3600.0).unwrap();
        assert_eq!((storm.fog, storm.thunder), (0.0, 1.0));
    }

    #[test]
    fn amounts_become_strengths() {
        let rain = |mm| strength(mm, 0.5, 12.0);
        assert_eq!((rain(0.0), rain(50.0)), (0.0, 1.0));
        assert!((0.05..0.1).contains(&rain(0.1)), "drizzle {}", rain(0.1));
        assert!((0.4..0.6).contains(&rain(2.0)), "ordinary rain {}", rain(2.0));
        assert!((0.8..0.95).contains(&rain(8.0)), "heavy rain {}", rain(8.0));
    }

    #[test]
    fn refuses_nonsense() {
        for bad in [json!({}), json!({"error": true}), json!({"hourly": {"time": []}}),
            json!({"hourly": {"time": [0, 5], "weather_code": [0, 0]}})] {
            assert!(Forecast::parse(&bad).is_err());
        }
    }
}
