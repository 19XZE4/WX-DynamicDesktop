//! MET Norway's forecast, put into the form of the usual one so that everything after this
//! can stay the same. Its first days are hourly and the rest comes in steps of six hours.

use serde_json::{json, Map, Value};

use super::http;

const HOUR: i64 = 3600;
/// More than any forecast has.
const MOST_HOURS: i64 = 24 * 16;
/// The longest step to draw a line across.
const MOST_STEP: i64 = 12 * HOUR;

struct Step<'a> {
    time: i64,
    now: &'a Value,
    /// What falls in the time after it: the symbol, mm in all, and for how long.
    symbol: &'a str,
    amount: f64,
    lasts: i64,
}

pub fn translate(reply: &Value) -> Result<Value, String> {
    let series = reply["properties"]["timeseries"].as_array().ok_or("no times in the forecast")?;
    let mut steps: Vec<Step> = Vec::new();
    for entry in series {
        let Some(time) = entry["time"].as_str().and_then(time) else { continue };
        let data = &entry["data"];
        let now = &data["instant"]["details"];
        let in_order = steps.last().is_none_or(|last| time > last.time && time - last.time <= MOST_STEP);
        if time % HOUR != 0 || !now.is_object() {
            continue;
        }
        if !in_order || steps.first().is_some_and(|first| time - first.time > MOST_HOURS * HOUR) {
            break;
        }
        let (next, lasts) = if data["next_1_hours"].is_object() {
            (&data["next_1_hours"], HOUR)
        } else {
            (&data["next_6_hours"], 6 * HOUR)
        };
        steps.push(Step {
            time,
            now,
            symbol: next["summary"]["symbol_code"].as_str().unwrap_or(""),
            amount: next["details"]["precipitation_amount"].as_f64().unwrap_or(0.0),
            lasts,
        });
    }
    let start = steps.first().ok_or("the forecast is empty")?.time;
    let hours = (steps[steps.len() - 1].time - start) / HOUR + 1;

    let mut hourly = Map::new();
    let mut put = |name: &str, value: Value| match hourly.entry(name).or_insert_with(|| json!([])) {
        Value::Array(list) => list.push(value),
        _ => {}
    };
    for hour in 0..hours {
        let time = start + hour * HOUR;
        let after = steps.partition_point(|s| s.time <= time);
        let (a, b) = (&steps[after - 1], &steps[after.min(steps.len() - 1)]);
        let part = if b.time > a.time { (time - a.time) as f64 / (b.time - a.time) as f64 } else { 0.0 };
        let get = |name: &str| {
            let from = a.now[name].as_f64()?;
            Some(from + (b.now[name].as_f64().unwrap_or(from) - from) * part)
        };
        // Rain and snow count for the hour before, as in the usual forecast. Before the
        // first hour nothing is known, so that one takes what comes next.
        let before = &steps[steps.partition_point(|s| s.time < time).max(1) - 1];
        let covered = time <= before.time + before.lasts;
        let symbol = if covered { before.symbol } else { "" };
        let cover = get("cloud_area_fraction");
        let falls = Falls::read(symbol, before.amount.max(0.0) * HOUR as f64 / before.lasts as f64);
        let code = falls.code.or_else(|| {
            let cover = cover?;
            Some(if cover < 12.5 { 0 } else if cover < 37.5 { 1 } else if cover < 87.5 { 2 } else { 3 })
        });
        put("time", json!(time));
        put("weather_code", json!(code));
        put("rain", json!(falls.rain));
        // In cm of fresh snow; 7 cm of it is 10 mm of water.
        put("snowfall", json!(falls.snow * 0.7));
        put("cloud_cover", json!(cover));
        put("cloud_cover_low", json!(get("cloud_area_fraction_low")));
        put("cloud_cover_mid", json!(get("cloud_area_fraction_medium")));
        put("cloud_cover_high", json!(get("cloud_area_fraction_high")));
        put("relative_humidity_2m", json!(get("relative_humidity")));
        put("wind_speed_10m", json!(get("wind_speed")));
        // Not a line between two directions, which could go the long way round.
        put("wind_direction_10m", json!(a.now["wind_from_direction"].as_f64()));
    }
    Ok(json!({ "hourly": hourly }))
}

#[derive(Debug, PartialEq)]
struct Falls {
    code: Option<u32>,
    rain: f64,
    snow: f64,
}

impl Falls {
    /// A symbol is made up of parts, such as "heavyrainshowersandthunder_day".
    fn read(symbol: &str, amount: f64) -> Falls {
        let symbol = symbol.split('_').next().unwrap_or("");
        let has = |part: &str| symbol.contains(part);
        // Light, ordinary, heavy.
        let pick = |codes: [u32; 3]| codes[if has("light") { 0 } else if has("heavy") { 2 } else { 1 }];
        let showers = has("showers");
        let (code, rain, snow) = if has("sleet") {
            (pick([66, 66, 67]), amount / 2.0, amount / 2.0)
        } else if has("snow") {
            (if showers { pick([85, 85, 86]) } else { pick([71, 73, 75]) }, 0.0, amount)
        } else if has("rain") {
            (if showers { pick([80, 81, 82]) } else { pick([61, 63, 65]) }, amount, 0.0)
        } else {
            return Falls { code: has("fog").then_some(45), rain: 0.0, snow: 0.0 };
        };
        let code = if has("thunder") { pick([95, 95, 97]) } else { code };
        Falls { code: Some(code), rain, snow }
    }
}

/// Reads "2026-12-31T22:00:00Z" as seconds since 1970.
fn time(text: &str) -> Option<i64> {
    let (day, clock) = text.strip_suffix('Z')?.split_once('T')?;
    let numbers = |text: &str, mark: char| -> Option<[u32; 3]> {
        let mut parts = text.split(mark).map(|n| n.parse().ok());
        Some([parts.next()??, parts.next()??, parts.next()??])
    };
    let ([year, month, day], [hour, minute, second]) = (numbers(day, '-')?, numbers(clock, ':')?);
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day)
        || hour > 23 || minute > 59 || second > 59
    {
        return None;
    }
    let days = http::days(year.into(), month.into(), day.into());
    Some(days * 86_400 + i64::from(hour * 3600 + minute * 60 + second))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::forecast::Forecast;

    fn entry(time: &str, cover: f64, next: &str, symbol: &str, amount: f64) -> Value {
        let mut data = json!({ "instant": { "details": {
            "cloud_area_fraction": cover, "cloud_area_fraction_low": cover, "cloud_area_fraction_medium": 0.0,
            "cloud_area_fraction_high": 0.0, "relative_humidity": 80.0, "wind_from_direction": 350.0, "wind_speed": 4.0,
        }}});
        if !next.is_empty() {
            data[next] = json!({ "summary": { "symbol_code": symbol }, "details": { "precipitation_amount": amount } });
        }
        json!({ "time": time, "data": data })
    }

    fn reply(entries: &[Value]) -> Value {
        json!({ "type": "Feature", "properties": { "timeseries": entries } })
    }

    #[test]
    fn reads_hours_and_longer_steps() {
        let made = translate(&reply(&[
            entry("2026-12-31T22:00:00Z", 0.0, "next_1_hours", "clearsky_night", 0.0),
            entry("2026-12-31T23:00:00Z", 100.0, "next_1_hours", "rain", 2.0),
            entry("2027-01-01T00:00:00Z", 100.0, "next_6_hours", "lightsnowshowers_day", 6.0),
            entry("2027-01-01T06:00:00Z", 40.0, "", "", 0.0),
        ])).unwrap();
        let hourly = &made["hourly"];
        assert_eq!(hourly["time"][0], 1_798_754_400);
        assert_eq!(hourly["time"].as_array().unwrap().len(), 9);
        assert_eq!(hourly["weather_code"], json!([0, 3, 63, 85, 85, 85, 85, 85, 85]));
        assert_eq!((&hourly["rain"][2], &hourly["snowfall"][3]), (&json!(2.0), &json!(0.7)));
        assert_eq!(hourly["cloud_cover"][5], 70.0, "halfway between the steps");
        let forecast = Forecast::parse(&made).unwrap();
        let at = |hour: f64| forecast.at(1_798_754_400.0 + hour * 3600.0).unwrap();
        assert_eq!((at(0.0).cloud_low, at(0.0).rain), (0.0, 0.0));
        assert!(at(1.5).rain > 0.4 && at(1.5).cloud_low > 0.95, "{:?}", at(1.5));
        assert!(at(5.0).snow > 0.3 && at(5.0).rain == 0.0, "{:?}", at(5.0));
        assert!(forecast.at(1_798_754_400.0 + 9.0 * 3600.0).is_none());
    }

    #[test]
    fn every_symbol_looks_like_its_name() {
        let mut symbols = vec![];
        for strength in ["light", "", "heavy"] {
            for kind in ["rain", "sleet", "snow"] {
                for rest in ["", "showers", "andthunder", "showersandthunder"] {
                    symbols.push(format!("{strength}{kind}{rest}"));
                }
            }
        }
        // Spelled like this by the service.
        symbols.extend(["lightssleetshowersandthunder", "lightssnowshowersandthunder"].map(String::from));
        for symbol in symbols {
            let made = translate(&reply(&[
                entry("2026-12-31T22:00:00Z", 90.0, "next_1_hours", &format!("{symbol}_polartwilight"), 1.0),
                entry("2026-12-31T23:00:00Z", 90.0, "next_1_hours", &symbol, 1.0),
            ])).unwrap();
            let now = Forecast::parse(&made).unwrap().at(1_798_756_200.0).unwrap();
            let seen = format!("{symbol}: {now:?}");
            assert_eq!(now.rain > 0.0, !symbol.contains("snow"), "{seen}");
            assert_eq!(now.snow > 0.0, !symbol.contains("rain"), "{seen}");
            assert_eq!(now.sleet > 0.0, symbol.contains("sleet"), "{seen}");
            assert_eq!(now.thunder > 0.0, symbol.contains("thunder"), "{seen}");
        }
        for (symbol, code) in [("clearsky_day", None), ("fair_night", None), ("cloudy", None), ("fog", Some(45)), ("", None)] {
            assert_eq!(Falls::read(symbol, 3.0), Falls { code, rain: 0.0, snow: 0.0 }, "{symbol}");
        }
    }

    #[test]
    fn copes_with_damage() {
        let good = |time| entry(time, 50.0, "next_1_hours", "cloudy", 0.0);
        let hours = |entries: &[Value]| translate(&reply(entries)).map(|v| v["hourly"]["time"].as_array().unwrap().len());
        assert!(hours(&[]).is_err() && hours(&[json!(null), json!({ "time": 5 })]).is_err());
        assert_eq!(hours(&[good("2026-12-31T22:00:00Z"), good("2026-12-31T20:00:00Z")]), Ok(1), "goes back");
        assert_eq!(hours(&[good("2026-12-31T22:00:00Z"), good("9999-12-31T20:00:00Z")]), Ok(1), "a huge gap");
        assert_eq!(hours(&[good("2026-12-31T22:00:00Z"), good("2026-12-31T22:30:00Z"), good("2027-01-01T00:00:00Z")]), Ok(3));
        let wild = json!({ "time": "2026-12-31T22:00:00Z", "data": { "instant": { "details": { "cloud_area_fraction": 1e300 } },
            "next_1_hours": { "summary": { "symbol_code": "rain" }, "details": { "precipitation_amount": -1e300 } } } });
        let now = Forecast::parse(&translate(&reply(&[wild])).unwrap()).unwrap().at(1_798_754_400.0).unwrap();
        assert!((0.0..=1.0).contains(&now.rain) && now.cloud_low <= 1.0);
        for bad in ["", "Z", "2026-13-01T00:00:00Z", "2026-01-01T24:00:00Z", "2026-01-01", "x-y-zTa:b:cZ", "4294967295-1-1T0:0:0Z"] {
            assert_eq!(time(bad), None, "{bad}");
        }
        assert_eq!(time("1970-01-01T01:00:00Z"), Some(3600));
    }
}
