//! City search, for people who would rather not share their location.

use serde_json::Value;

use super::http::{self, Url};

/// A city to choose from. The name is ready to show: "Portland, Oregon, United States".
#[derive(Clone, Debug, PartialEq)]
pub struct City {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

const HOST: &str = "geocoding-api.open-meteo.com";

/// Best match first; empty when nothing matches. Waits on the network, so keep it off
/// the UI thread. The error is fit to show to a person.
pub fn search(query: &str) -> Result<Vec<City>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    if let Some(spot) = coordinates(query) {
        return Ok(vec![spot]);
    }
    let path = format!("/v1/search?name={}&count=10&language=en&format=json", encode(query));
    http::get(&Url::new(HOST, path))
        .and_then(|reply| {
            serde_json::from_str(&reply.body).map_err(|e| http::Error::Unreadable(e.to_string()))
        })
        .map(|json| parse(&json))
        .map_err(|error| {
            super::note(&format!("city search failed: {error}"));
            match error {
                http::Error::Refused(_) => "City search is busy. Try again in a few minutes.",
                _ => "No answer from the city search. You can also type numbers, like 45.5, -122.7",
            }
            .into()
        })
}

/// "45.5, -122.7" is a place too, and one that needs nobody to look it up.
fn coordinates(text: &str) -> Option<City> {
    let (north, east) = text.split_once(',')?;
    let read = |text: &str, most: f64| text.trim().parse().ok().filter(|v: &f64| v.abs() <= most);
    let (latitude, longitude) = (read(north, 90.0)?, read(east, 180.0)?);
    Some(City { name: format!("{latitude}, {longitude}"), latitude, longitude })
}

fn parse(json: &Value) -> Vec<City> {
    let Some(results) = json["results"].as_array() else { return Vec::new() };
    results
        .iter()
        .filter_map(|r| {
            let mut parts: Vec<&str> = Vec::new();
            for key in ["name", "admin1", "country"] {
                if let Some(part) = r[key].as_str() {
                    if !part.is_empty() && !parts.contains(&part) {
                        parts.push(part);
                    }
                }
            }
            r["name"].as_str()?;
            Some(City {
                name: parts.join(", "),
                latitude: r["latitude"].as_f64()?,
                longitude: r["longitude"].as_f64()?,
            })
        })
        .collect()
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_places() {
        let found = parse(&json!({ "results": [
            { "name": "Portland", "admin1": "Oregon", "country": "United States",
              "latitude": 45.52, "longitude": -122.68 },
            { "name": "Berlin", "admin1": "Berlin", "country": "Germany",
              "latitude": 52.5, "longitude": 13.4 },
            { "name": "Nowhere" },
        ]}));
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Portland, Oregon, United States", "Berlin, Germany"]);
        assert!(parse(&json!({ "generationtime_ms": 0.5 })).is_empty());
    }

    #[test]
    fn takes_coordinates_without_asking() {
        let found = search(" 45.5, -122.7 ").unwrap();
        assert_eq!((found[0].latitude, found[0].longitude, &found[0].name[..]), (45.5, -122.7, "45.5, -122.7"));
        for city in ["Portland, Oregon", "91, 0", "0, 181", "nan, 0", "45.5", "1, 2, 3", ","] {
            assert!(coordinates(city).is_none(), "{city}");
        }
    }

    #[test]
    fn encodes() {
        assert_eq!(encode("São Paulo&x=1"), "S%C3%A3o%20Paulo%26x%3D1");
    }

    /// Needs the internet and Windows: `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn finds_a_real_city() {
        let found = search("Portland, Oregon").unwrap();
        assert!(found[0].name.starts_with("Portland, Oregon"), "{found:?}");
        assert!((found[0].latitude - 45.5).abs() < 0.3);
        assert!(search("zzqqxxyy").unwrap().is_empty());
    }
}
