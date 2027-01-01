//! About where the PC is, from its internet address: for when Windows doesn't say. Good to
//! the town or the next one over, which is enough for the sun and the weather.
//!
//! GeoJS is asked first. It keeps no list of who asked, and says how sure it is. ipwho.is
//! steps in when it isn't there or only knows the country.

use serde_json::Value;

use super::http::{self, Url};
use crate::state::Place;

const SERVICES: [(&str, &str); 2] = [("get.geojs.io", "/v1/ip/geo.json"), ("ipwho.is", "/")];
/// In km. A country's middle can be anywhere, such as an empty field in Kansas.
const VAGUE: f64 = 200.0;
/// A VPN puts the PC in another country. The time zone is right more often, and a sun that
/// is hours off looks broken. China's west is almost this far from its own time zone.
const FAR: f64 = 50.0;

/// `guess` is the place from the time zone, to check the answer by.
pub fn find(guess: Place) -> Option<Place> {
    SERVICES.iter().find_map(|&(host, path)| {
        let url = Url { named: true, ..Url::new(host, path.into()) };
        let found = http::get(&url).map_err(|e| e.to_string()).and_then(|reply| read(&reply.body, guess));
        // Never the place itself: people share their logs.
        found.map_err(|why| super::note(&format!("no place from {host}: {why}"))).ok()
    })
}

fn read(body: &str, guess: Place) -> Result<Place, String> {
    let json: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if json["success"] == false {
        return Err("it doesn't know this address".into());
    }
    // One sends numbers and the other sends them as text.
    let number = |name: &str| json[name].as_f64().or_else(|| json[name].as_str()?.trim().parse().ok());
    let (Some(latitude), Some(longitude)) = (number("latitude"), number("longitude")) else {
        return Err("no place in the answer".into());
    };
    let place = Place { latitude, longitude };
    if !super::real(place) || (latitude == 0.0 && longitude == 0.0) {
        return Err("an impossible place".into());
    }
    if number("accuracy").is_some_and(|km| km > VAGUE) {
        return Err("it only knows the country".into());
    }
    let apart = (longitude - guess.longitude).rem_euclid(360.0);
    if apart.min(360.0 - apart) > FAR {
        return Err("the time zone says otherwise, so this looks like a VPN".into());
    }
    Ok(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEST: Place = Place { latitude: 38.0, longitude: -120.0 };

    #[test]
    fn reads_both_services() {
        let geojs = r#"{"ip":"1.2.3.4","accuracy":20,"latitude":"37.3394","longitude":"-121.8950","city":"San Jose"}"#;
        let ipwho = r#"{"ip":"1.2.3.4","success":true,"latitude":37.3394,"longitude":-121.895,"postal":"95025"}"#;
        for body in [geojs, ipwho] {
            assert_eq!(read(body, WEST), Ok(Place { latitude: 37.3394, longitude: -121.895 }), "{body}");
        }
    }

    #[test]
    fn turns_down_what_would_look_broken() {
        for bad in [
            "", "<html>Sign in</html>", "{}", "null", r#"{"success":false,"message":"Reserved range"}"#,
            r#"{"latitude":"nil","longitude":"nil"}"#, r#"{"latitude":"NaN","longitude":"-120"}"#,
            r#"{"latitude":0,"longitude":0}"#, r#"{"latitude":91,"longitude":-120}"#,
            r#"{"latitude":"37.751","longitude":"-97.822","accuracy":1000}"#,
            // Amsterdam, by VPN.
            r#"{"latitude":52.37,"longitude":4.89}"#,
        ] {
            assert!(read(bad, WEST).is_err(), "{bad}");
        }
        // Either side of the date line is close by.
        let fiji = Place { latitude: -18.0, longitude: 180.0 };
        assert!(read(r#"{"latitude":-13.8,"longitude":-171.8}"#, fiji).is_ok());
        // Ürümqi keeps Beijing's time.
        let china = Place { latitude: 35.0, longitude: 120.0 };
        assert!(read(r#"{"latitude":43.8,"longitude":87.6}"#, china).is_ok());
    }

    /// Needs the internet and Windows: `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn asks_for_real() {
        println!("{:?}", find(super::super::location::guess()));
    }
}
