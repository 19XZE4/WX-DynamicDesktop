//! City search, for people who would rather not share their location.

use serde_json::Value;

use super::http;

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
    let path = format!("/v1/search?name={}&count=10&language=en&format=json", encode(query));
    http::get(HOST, &path)
        .and_then(|reply| {
            serde_json::from_str(&reply.body).map_err(|e| http::Error::NoAnswer(e.to_string()))
        })
        .map(|json| parse(&json))
        .map_err(|error| {
            super::note(&format!("city search failed: {error}"));
            match error {
                http::Error::Refused(_) => "City search is busy. Try again in a few minutes.",
                _ => "Couldn't search for cities. Check your internet connection and try again.",
            }
            .into()
        })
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
