//! The forecast itself: asking for it, reading it, and working out the weather at any moment.

use serde_json::Value;

use super::{air, clouds};
use crate::state::{Conditions, Place};

pub const HOST: &str = "api.open-meteo.com";
const HOUR: f64 = 3600.0;

/// Goes behind "/v1/forecast".
pub fn query(place: &Place) -> String {
    format!(
        "?latitude={:.2}&longitude={:.2}&timeformat=unixtime&forecast_days=7\
         &wind_speed_unit=ms&hourly=weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,\
         cloud_cover_high,rain,showers,snowfall,visibility,relative_humidity_2m,wind_speed_10m,wind_direction_10m",
        place.latitude, place.longitude
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hour {
    weather: Conditions,
    /// The low cloud that the rain, snow or thunder of this hour falls from.
    shower_cloud: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    start: f64,
    /// Clouds, fog and wind are as they are on the hour; rain, snow and thunder describe
    /// the hour that led up to it.
    hours: Vec<Hour>,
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
        // Hours without any weather: ones at the end are no forecast at all, and a gap in
        // the middle keeps the weather of the hour before.
        let told = |i: &usize| {
            ["weather_code", "cloud_cover"].iter().any(|&name| hourly[name][*i].is_number())
        };
        let first = (0..times.len()).find(told).ok_or("no weather in the forecast")?;
        let last = (0..times.len()).rfind(told).unwrap_or(first);
        let hours = (0..=last)
            .map(|i| (0..=i).rfind(told).unwrap_or(first))
            .map(|i| {
                // Some models leave gaps, which arrive as null.
                let get = |name: &str| match name {
                    "pm10" | "pm2_5" | "dust" => air::reading(json, name, start + i as f64 * HOUR),
                    _ => hourly[name][i].as_f64().map(|v| v as f32),
                }
                .filter(|v| v.abs() < 1e6);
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
        let (before, after, t) = self.around(unix);
        let sky = before.weather.mix(&after.weather, t);
        // An hour's total belongs to the middle of that hour, not its end.
        let (before, after, t) = self.around(unix + HOUR / 2.0);
        let falls = |hour: &Hour| hour.weather.rain.max(hour.weather.snow).max(hour.weather.thunder);
        let (one, two) = (falls(before), falls(after));
        // Between a wet hour and a dry one it starts or stops within 20 minutes around the
        // full hour. Spread any further, it would rain through most of the dry hour.
        let t = if one.min(two) == 0.0 { ((t - 0.5) * 3.0 + 0.5).clamp(0.0, 1.0) } else { t };
        let falling = before.weather.mix(&after.weather, t);
        // The clouds close in with the first drops, not in step with the amount.
        let now = falling.rain.max(falling.snow).max(falling.thunder);
        let full = (0.7 * one.max(two)).min(0.1);
        let closed_in = if full > 0.0 { (now / full).min(1.0) } else { 0.0 };
        let shower_cloud = before.shower_cloud.max(after.shower_cloud) * closed_in;
        Some(Conditions {
            cloud_low: sky.cloud_low.max(shower_cloud),
            rain: falling.rain,
            snow: falling.snow,
            thunder: falling.thunder,
            sleet: falling.sleet,
            hail: falling.hail,
            ..sky
        })
    }

    /// The hours either side of a moment, and how far it is from the first to the second.
    fn around(&self, unix: f64) -> (&Hour, &Hour, f32) {
        let end = self.hours.len() - 1;
        let at = ((unix - self.start) / HOUR).clamp(0.0, end as f64);
        let i = at as usize;
        (&self.hours[i], &self.hours[(i + 1).min(end)], at.fract() as f32)
    }
}

/// An amount in mm per hour as 0 to 1. Rises quickly at first, as it looks to the eye:
/// half a millimetre more matters in drizzle and is lost in a downpour.
fn strength(amount: f32, scale: f32, most: f32) -> f32 {
    ((amount / scale).ln_1p() / (most / scale).ln_1p()).min(1.0)
}

/// The least rain and snow, in mm of water per hour, that a weather code stands for.
fn least(code: u32) -> (f32, f32) {
    match code {
        51 | 56 | 61 | 66 | 80 => (0.1, 0.0),
        53 | 95 | 96 => (0.5, 0.0),
        55 | 57 => (1.0, 0.0),
        63 | 67 | 81 | 97 | 99 => (2.0, 0.0),
        65 | 82 => (5.0, 0.0),
        71 | 77 | 85 => (0.0, 0.1),
        73 => (0.0, 0.3),
        75 | 86 => (0.0, 1.1),
        _ => (0.0, 0.0),
    }
}

fn hour(get: &dyn Fn(&str) -> Option<f32>) -> Hour {
    let code = get("weather_code").unwrap_or(0.0) as u32;
    let cover = |name| get(name).map(|v| (v / 100.0).clamp(0.0, 1.0));
    let sky = clouds::settle(
        code,
        cover("cloud_cover"),
        [cover("cloud_cover_low"), cover("cloud_cover_mid"), cover("cloud_cover_high")],
    );

    let mut rain = (get("rain").unwrap_or(0.0) + get("showers").unwrap_or(0.0)).max(0.0);
    // Snowfall is given as cm of fresh snow; 7 cm of it is 10 mm of water.
    let mut snow = (get("snowfall").unwrap_or(0.0) * 10.0 / 7.0).max(0.0);
    // Amounts are rounded, and some models leave them out, so what the code promises can
    // read as next to nothing. A storm that comes with snow needs no rain as well.
    let (least_rain, least_snow) = least(code);
    if !(code >= 95 && snow > 0.0) {
        rain = rain.max(least_rain);
    }
    snow = snow.max(least_snow);

    let falls = rain + snow > 0.0;
    let (rain, snow) = (strength(rain, 0.5, 12.0), strength(snow, 0.2, 2.5));
    let air = air::air(get, code, rain.max(snow));

    let weather = Conditions {
        cloud_low: sky.layers[0],
        cloud_mid: sky.layers[1],
        cloud_high: sky.layers[2],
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
        // Freezing rain, and any rain with snow in it. Freezing drizzle looks like any other.
        sleet: if matches!(code, 66 | 67) || rain > 0.0 && snow > 0.0 { 1.0 } else { 0.0 },
        hail: match code {
            96 => 0.6,
            99 => 1.0,
            _ => 0.0,
        },
        wind_speed: get("wind_speed_10m").unwrap_or(0.0).clamp(0.0, 80.0),
        wind_from: get("wind_direction_10m").unwrap_or(270.0).rem_euclid(360.0),
    };
    let falls = falls || weather.thunder > 0.0;
    Hour { weather, shower_cloud: if falls { clouds::for_showers(code, sky.total) } else { 0.0 } }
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
            assert!((now.cloud_low - before.cloud_low).abs() < 0.3, "minute {minute}");
            assert!((now.rain - before.rain).abs() < 0.06, "minute {minute}");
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
    fn sleet_and_hail() {
        let now = |code: u32, rain: f32, snowfall: f32| {
            let hours = made(json!({
                "time": [0, 3600, 7200], "weather_code": [code, code, code], "cloud_cover": [100, 100, 100],
                "rain": [rain, rain, rain], "snowfall": [snowfall, snowfall, snowfall],
            }));
            let c = hours.at(3600.0).unwrap();
            (c.sleet, c.hail, c.rain > 0.0)
        };
        assert_eq!(now(67, 2.0, 0.0), (1.0, 0.0, true));
        assert_eq!(now(73, 1.0, 0.5), (1.0, 0.0, true), "rain and snow together");
        assert_eq!(now(56, 0.1, 0.0), (0.0, 0.0, true));
        assert_eq!(now(63, 2.0, 0.0), (0.0, 0.0, true));
        assert_eq!(now(95, 2.0, 0.0), (0.0, 0.0, true));
        assert_eq!(now(96, 2.0, 0.0), (0.0, 0.6, true));
        assert_eq!(now(99, 2.0, 0.0), (0.0, 1.0, true));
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
    fn rain_falls_from_a_closed_sky_and_stops_near_the_hour() {
        // Real hours: rain under 100% cloud, with next to none of it given as low.
        let forecast = made(json!({
            "time": [0, 3600, 7200, 10800], "weather_code": [3, 51, 3, 0],
            "rain": [0, 0.1, 0, 0], "cloud_cover": [100, 100, 100, 0],
            "cloud_cover_low": [4, 4, 4, 0], "cloud_cover_mid": [0, 10, 0, 0],
            "cloud_cover_high": [99, 99, 99, 0],
        }));
        let at = |minute: f64| forecast.at(minute * 60.0).unwrap();
        assert!(at(30.0).rain > 0.05 && at(30.0).cloud_low > 0.95, "{:?}", at(30.0));
        assert!(at(5.0).cloud_low > 0.9, "closed before the rain is at its heaviest");
        assert!(at(45.0).rain > 0.05 && at(75.0).rain == 0.0);
        assert!(at(75.0).cloud_low < 0.1, "high cloud alone lets the sun through");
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
    fn copes_with_gaps_and_wild_numbers() {
        let gaps = made(json!({
            "time": [0, 3600, 7200, 10800, 14400], "weather_code": [null, 3, null, 3, null],
            "cloud_cover": [null, 100, null, 100, null],
        }));
        for hour in 0..4 {
            assert_eq!(gaps.at(hour as f64 * HOUR).unwrap().cloud_low, 1.0, "hour {hour}");
        }
        assert!(gaps.at(3.5 * HOUR).is_none(), "nothing is known by then");
        let wild = made(json!({
            "time": [0, 3600], "weather_code": [-7, 1e300], "cloud_cover": [1e300, -5],
            "rain": [1e300, 900000], "snowfall": [-4, 1e30], "visibility": [0, -1e300],
            "wind_speed_10m": [1e300, 90000], "wind_direction_10m": [1e300, -720],
        }));
        for minute in 0..60 {
            let w = wild.at(minute as f64 * 60.0).unwrap();
            for v in [w.cloud_low, w.cloud_mid, w.cloud_high, w.fog, w.haze, w.rain, w.snow, w.thunder] {
                assert!((0.0..=1.0).contains(&v), "{w:?}");
            }
            assert!((0.0..=80.0).contains(&w.wind_speed) && (0.0..=360.0).contains(&w.wind_from), "{w:?}");
        }
    }

    #[test]
    fn refuses_nonsense() {
        for bad in [json!({}), json!({"error": true}), json!({"hourly": {"time": []}}),
            json!({"hourly": {"time": [0, 3600], "weather_code": [null, null]}}),
            json!({"hourly": {"time": [0, 5], "weather_code": [0, 0]}})] {
            assert!(Forecast::parse(&bad).is_err());
        }
    }

    /// What a person expects to see for every code in Open-Meteo's list, first with figures
    /// that belong to it, then with the amounts missing, as some models send them.
    #[test]
    fn every_weather_code_looks_like_its_name() {
        // Code, cover %, low, middle, high, rain mm, showers mm, snowfall cm, visibility m, humidity %
        let codes: [(u32, [f32; 9]); 28] = [
            (0, [5., 5., 0., 0., 0., 0., 0., 30000., 60.]),
            (1, [30., 25., 5., 0., 0., 0., 0., 25000., 65.]),
            (2, [60., 55., 10., 5., 0., 0., 0., 24000., 70.]),
            (3, [100., 80., 90., 50., 0., 0., 0., 20000., 75.]),
            (45, [100., 100., 0., 0., 0., 0., 0., 24000., 99.]),
            (48, [30., 30., 0., 0., 0., 0., 0., 300., 99.]),
            (51, [100., 90., 60., 0., 0.2, 0., 0., 12000., 92.]),
            (53, [100., 95., 80., 0., 0.7, 0., 0., 8000., 94.]),
            (55, [100., 100., 90., 0., 1.1, 0., 0., 5000., 96.]),
            (56, [100., 90., 60., 0., 0.2, 0., 0., 9000., 95.]),
            (57, [100., 100., 90., 0., 1.1, 0., 0., 4000., 97.]),
            (61, [100., 80., 100., 90., 1.6, 0., 0., 11000., 92.]),
            (63, [100., 90., 100., 90., 4.0, 0., 0., 7000., 95.]),
            (65, [100., 100., 100., 90., 9.0, 0., 0., 3000., 97.]),
            (66, [100., 90., 100., 90., 1.6, 0., 0., 7000., 95.]),
            (67, [100., 100., 100., 90., 8.0, 0., 0., 3000., 97.]),
            (71, [100., 80., 100., 90., 0., 0., 0.14, 6000., 92.]),
            (73, [100., 90., 100., 90., 0., 0., 0.5, 2000., 94.]),
            (75, [100., 100., 100., 90., 0., 0., 1.4, 400., 96.]),
            (77, [100., 100., 20., 0., 0., 0., 0.07, 5000., 92.]),
            (80, [45., 40., 20., 0., 0., 0.8, 0., 20000., 80.]),
            (81, [65., 60., 30., 10., 0., 4.0, 0., 12000., 85.]),
            (82, [95., 80., 70., 60., 0., 12.0, 0., 5000., 92.]),
            (85, [45., 40., 20., 0., 0., 0., 0.14, 9000., 85.]),
            (86, [90., 80., 60., 0., 0., 0., 1.4, 900., 93.]),
            (95, [60., 40., 50., 60., 0., 3.0, 0., 15000., 85.]),
            (96, [80., 60., 60., 80., 0., 4.0, 0., 12000., 88.]),
            (99, [100., 90., 90., 100., 0., 12.0, 0., 6000., 93.]),
        ];
        // Heavy storms without hail come as 97; everything else about them is like 99.
        let heavy_storm = (97, codes[27].1);
        let mut strengths = std::collections::HashMap::new();
        for amounts in [true, false] {
            for (code, v) in codes.into_iter().chain([heavy_storm]) {
                let amount = |i: usize| if amounts { json!([v[i], v[i]]) } else { json!(null) };
                let both = |i: usize| json!([v[i], v[i]]);
                let now = made(json!({
                    "time": [0, 3600], "weather_code": [code, code], "cloud_cover": both(0),
                    "cloud_cover_low": both(1), "cloud_cover_mid": both(2), "cloud_cover_high": both(3),
                    "rain": amount(4), "showers": amount(5), "snowfall": amount(6),
                    "visibility": both(7), "relative_humidity_2m": both(8),
                })).at(1800.0).unwrap();
                let seen = format!("code {code}, amounts {amounts}: {now:?}");
                let wet = matches!(code, 51..=67 | 80..=82 | 95..=99);
                let white = matches!(code, 71..=77 | 85 | 86);
                assert_eq!((now.rain > 0.0, now.snow > 0.0), (wet, white), "{seen}");
                assert_eq!(now.thunder > 0.0, code >= 95, "{seen}");
                assert_eq!(now.fog >= 0.6, matches!(code, 45 | 48), "{seen}");
                assert!(now.haze + now.smoke + now.dust < 0.3, "{seen}");
                let low = match code {
                    0 => 0.0..0.05,
                    1 => 0.1..0.4,
                    2 => 0.4..0.7,
                    48 => 0.2..0.4, // Fog under an open sky.
                    80 | 81 | 85 => 0.6..0.85, // Showers leave some blue.
                    _ => 0.8..1.01,
                };
                assert!(low.contains(&now.cloud_low), "{seen}");
                strengths.insert((amounts, code), now.rain.max(now.snow));
            }
            let steps = [
                [51, 53, 55], [51, 56, 57], [61, 63, 65], [61, 66, 67], [71, 73, 75], [77, 73, 75],
                [80, 81, 82], [71, 85, 86], [80, 95, 97], [80, 96, 99],
            ];
            for [light, more, most] in steps {
                let of = |code| strengths[&(amounts, code)];
                assert!(of(light) <= of(more) && of(more) < of(most), "{light} {more} {most}: {amounts}");
            }
            // As heavy as the picker's "Rain", "Heavy rain" and "Snow" at least look.
            for (code, least) in [(63, 0.45), (65, 0.7), (82, 0.7), (75, 0.6), (86, 0.6), (99, 0.45)] {
                assert!(strengths[&(amounts, code)] >= least, "{code}: {:?}", strengths[&(amounts, code)]);
            }
        }
    }

    #[test]
    fn no_code_rains_from_an_open_sky() {
        for code in 0..=99 {
            for (rain, snowfall) in [(0.0, 0.0), (0.3, 0.0), (0.0, 0.2), (20.0, 5.0)] {
                let now = made(json!({
                    "time": [0, 3600], "weather_code": [code, code], "cloud_cover": [10, 10],
                    "rain": [rain, rain], "snowfall": [snowfall, snowfall],
                })).at(1800.0).unwrap();
                let falls = now.rain.max(now.snow).max(now.thunder);
                assert!(falls == 0.0 || now.cloud_low > 0.7, "code {code}: {now:?}");
                assert!(now.rain <= 1.0 && now.snow <= 1.0 && now.cloud_low <= 1.0, "code {code}: {now:?}");
            }
        }
    }

    /// What reaches the screen, second by second, through every hour, midnight and the end
    /// of the forecast.
    #[test]
    fn the_picture_never_jumps() {
        let real: Value = serde_json::from_str(include_str!("testdata/forecast.json")).unwrap();
        let wild = json!({ "hourly": {
            "time": (0..12).map(|h| h * 3600).collect::<Vec<_>>(),
            "weather_code": [0, 97, 0, 45, 75, 3, 80, 65, 0, 48, 86, 95],
            "cloud_cover": [0, 100, 0, 100, 100, 100, 40, 100, 0, 0, 100, 60],
            "visibility": [40000, 5000, 40000, 100, 300, 20000, 20000, 4000, 40000, 100, 800, 9000],
            "relative_humidity_2m": [40, 95, 40, 99, 95, 80, 80, 95, 40, 99, 90, 90],
        }});
        for json in [real, wild] {
            let forecast = Forecast::parse(&json).unwrap();
            let mut blend = crate::state::Blend::default();
            let mut before = None;
            for second in 0..(forecast.hours.len() + 1) * 3600 {
                let target = forecast.at(forecast.start + second as f64).unwrap_or_default();
                let now = blend.step(target, crate::state::Follow::Slowly, 1.0, 1.0);
                let values = |c: &Conditions| [
                    c.cloud_low, c.cloud_mid, c.cloud_high, c.fog, c.haze, c.rain, c.snow, c.thunder,
                ];
                let last = values(&before.replace(now).unwrap_or(now));
                for (old, new) in last.into_iter().zip(values(&now)) {
                    assert!((new - old).abs() < 0.012, "second {second}: {old} to {new}");
                }
            }
        }
    }

    #[test]
    fn refuses_replies_that_are_not_a_forecast() {
        let read = |body: &str| Forecast::parse(&serde_json::from_str(body).ok()?).ok();
        for bad in [
            "", "null", "[]", "\"ok\"",
            "<!DOCTYPE html><html><body>Sign in to the hotel Wi-Fi</body></html>",
            r#"{"error":true,"reason":"Minutely API request limit exceeded. Please try again in one minute."}"#,
        ] {
            assert!(read(bad).is_none(), "{bad}");
        }
        let whole = include_str!("testdata/forecast.json").trim_end();
        assert!(read(whole).is_some());
        for end in (0..whole.len()).step_by(7).filter(|&end| whole.is_char_boundary(end)) {
            assert!(read(&whole[..end]).is_none(), "cut off after {end}");
        }
    }

    #[test]
    fn asks_for_a_place_to_within_a_kilometre() {
        let asked = query(&Place { latitude: 45.52345, longitude: -122.67621 });
        assert!(asked.starts_with("?latitude=45.52&longitude=-122.68&"), "{asked}");
        assert!(!asked.contains(' ') && asked.contains("&timeformat=unixtime&"));
        let asked = air::query(&Place { latitude: 45.52345, longitude: -122.67621 });
        assert!(asked.contains("latitude=45.52&longitude=-122.68&"), "{asked}");
    }
}
