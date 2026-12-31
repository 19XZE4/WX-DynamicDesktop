//! Where the weather comes from: the usual service, a ready-made backup, or an address of
//! the person's own choosing. Two kinds of service are understood: Open-Meteo, which can also
//! be paid for or run on one's own server, and MET Norway's forecast.

use std::net::Ipv4Addr;

use serde_json::Value;

use super::forecast::Forecast;
use super::http::{self, Error, Url};
use super::{air, forecast, met};
use crate::state::Place;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Source {
    #[default]
    Standard,
    Backup,
    /// An address that [`Source::read`] accepts, just as it was typed.
    Other(String),
}

/// The weather a service sent, in the usual form whichever kind it is.
pub struct Answer {
    pub reply: Value,
    /// How far the server's clock is ahead of the PC's, in seconds.
    pub ahead: f64,
}

const METEO: &str = "/v1/forecast";
const METEO_AIR: &str = "/v1/air-quality";
const MET: &str = "/weatherapi/locationforecast/2.0/complete";
const MET_HOST: &str = "api.met.no";

impl Source {
    /// What a person typed, or a line of the settings file. Nothing typed is the usual
    /// service; None is something that can't be an address.
    pub fn read(text: &str) -> Option<Source> {
        let text = text.trim();
        if text.is_empty() {
            return Some(Source::Standard);
        }
        let source = Source::Other(text.into());
        Address::read(text).map(|_| source)
    }

    /// The server's name, for the menu and the log. Never the whole address, which can hold
    /// a key that somebody paid for.
    pub fn name(&self) -> String {
        match self {
            Source::Standard => "Standard".into(),
            Source::Backup => "Backup".into(),
            Source::Other(text) => Address::read(text).map_or("Other".into(), |a| a.host),
        }
    }

    /// Who to ask while this one doesn't answer.
    pub fn stand_in(&self) -> Source {
        match self {
            Source::Standard => Source::Backup,
            _ => Source::Standard,
        }
    }

    fn address(&self) -> Option<Address> {
        match self {
            Source::Standard => Address::read(forecast::HOST),
            Source::Backup => Address::read(MET_HOST),
            Source::Other(text) => Address::read(text),
        }
    }

    /// Fetches the weather. Good only if it says what the sky is doing now.
    pub fn ask(&self, place: &Place) -> Result<Answer, Error> {
        let address = self.address().ok_or_else(|| Error::NoAnswer("not an address".into()))?;
        let answer = http::get(&address.weather(place))?;
        let now = super::clock();
        let ahead = answer.date.map_or(0.0, |date| date - now);
        let reply = understand(&answer.body, now + ahead)
            .map_err(|why| Error::Unreadable(format!("{} sent no forecast: {why}", address.host)))?;
        Ok(Answer { reply, ahead })
    }

    /// Where this service has the air quality, if it does.
    pub fn air(&self, place: &Place) -> Option<Url> {
        self.address()?.air(place)
    }
}

/// Reads either kind of forecast. One that doesn't cover the present is as bad as none: a
/// server that has stopped updating would take a good forecast's place.
fn understand(body: &str, now: f64) -> Result<Value, String> {
    let mut reply: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if reply["properties"]["timeseries"].is_array() {
        reply = met::translate(&reply)?;
    }
    Forecast::parse(&reply)?.at(now).ok_or("it is not for today")?;
    Ok(reply)
}

/// Tries an address before it is used. The error is fit to show to a person. Waits on the
/// network, so keep it off the UI thread.
pub fn check(text: &str) -> Result<Source, String> {
    let source = Source::read(text).ok_or("That doesn't look like a web address.")?;
    if source == Source::Standard {
        return Ok(source);
    }
    source.ask(&super::anywhere()).map(|_| source.clone()).map_err(|error| {
        super::note(&format!("weather source not accepted: {error}"));
        match error {
            Error::NoAnswer(_) => "No answer from that address. Check it, and your internet connection.",
            Error::Denied(_) => "That service said no. The address may be wrong or need a key.",
            Error::Refused(_) => "That service is busy or out of order. Try again later.",
            Error::Unreadable(_) => "That address works, but it has no forecast this app can read.",
        }
        .into()
    })
}

struct Address {
    secure: bool,
    host: String,
    port: u16,
    /// What comes before the part that every service of its kind shares.
    path: String,
    /// What to send along each time, such as a key: "" or "&apikey=...".
    extra: String,
    norway: bool,
}

impl Address {
    /// Takes the bare server name as well as a whole request copied from somewhere.
    fn read(text: &str) -> Option<Address> {
        let text = text.trim();
        if text.len() > 1000 || !text.bytes().all(|b| (0x21..0x7f).contains(&b)) {
            return None;
        }
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            None => (String::new(), text),
        };
        if !matches!(&scheme[..], "" | "http" | "https") {
            return None;
        }
        let rest = rest.split('#').next()?;
        let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (server, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
        let (host, port) = match server.split_once(':') {
            Some((host, port)) => (host, Some(port.parse::<u16>().ok().filter(|&p| p > 0)?)),
            None => (server, None),
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let good = |part: &str| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        if host.len() > 253 || !host.split('.').all(good) {
            return None;
        }
        // A word is not an address, unless it is plainly meant as one.
        if scheme.is_empty() && port.is_none() && !host.contains('.') && host != "localhost" {
            return None;
        }
        // The request says where the PC is, so it only goes unencrypted inside the home.
        let secure = !(at_home(&host) && scheme != "https");
        let port = port.unwrap_or(if secure { 443 } else { 80 });

        let norway = host == MET_HOST || path.contains("/locationforecast/");
        let path = path.trim_end_matches('/');
        let ends: &[&str] = if norway {
            &["/complete", "/compact", "/classic", "/complete.json", "/compact.json"]
        } else {
            &[METEO, "/v1"]
        };
        let path = ends.iter().find_map(|end| path.strip_suffix(end)).unwrap_or(path);
        let path = match (norway, path) {
            (true, path) if path.contains("/locationforecast/") => format!("{path}/complete"),
            (true, _) => MET.into(),
            (false, path) => path.into(),
        };
        let extra = query
            .split('&')
            .filter(|part| !part.is_empty() && !OURS.contains(&part.split('=').next().unwrap_or("")))
            .map(|part| format!("&{part}"))
            .collect();
        Some(Address { secure, host, port, path, extra, norway })
    }

    fn url(&self, host: &str, path: String) -> Url {
        Url { secure: self.secure, host: host.into(), port: self.port, path, named: self.norway }
    }

    fn weather(&self, place: &Place) -> Url {
        let Address { path, extra, .. } = self;
        let query = if self.norway {
            format!("?lat={:.2}&lon={:.2}", place.latitude, place.longitude)
        } else {
            METEO.to_string() + &forecast::query(place)
        };
        self.url(&self.host, format!("{path}{query}{extra}"))
    }

    fn air(&self, place: &Place) -> Option<Url> {
        if self.norway {
            return None;
        }
        // Open-Meteo has another server for it; one's own does both.
        let host = match &self.host[..] {
            forecast::HOST => air::HOST.into(),
            "customer-api.open-meteo.com" => format!("customer-{}", air::HOST),
            host => host.to_string(),
        };
        let Address { path, extra, .. } = self;
        Some(self.url(&host, format!("{path}{METEO_AIR}{}{extra}", air::query(place))))
    }
}

/// What the app fills in itself, or would change the form of the answer.
const OURS: [&str; 26] = [
    "latitude", "longitude", "lat", "lon", "altitude", "hourly", "daily", "current", "minutely_15",
    "current_weather", "timeformat", "timezone", "forecast_days", "past_days", "forecast_hours",
    "past_hours", "start_date", "end_date", "start_hour", "end_hour", "temperature_unit",
    "wind_speed_unit", "windspeed_unit", "precipitation_unit", "temporal_resolution", "format",
];

/// This PC, or one on the same home network.
fn at_home(host: &str) -> bool {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private() || ip.is_link_local();
    }
    !host.contains('.') || [".local", ".lan", ".home.arpa", ".internal"].iter().any(|end| host.ends_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEEDS: Place = Place { latitude: 53.80123, longitude: -1.55 };

    fn asked(text: &str) -> String {
        let url = Address::read(text).unwrap_or_else(|| panic!("{text}")).weather(&LEEDS);
        let scheme = if url.secure { "https" } else { "http" };
        format!("{scheme}://{}:{}{}", url.host, url.port, url.path)
    }

    #[test]
    fn takes_addresses_as_people_have_them() {
        let query = forecast::query(&LEEDS);
        for (typed, server, key) in [
            ("api.open-meteo.com", "https://api.open-meteo.com:443", ""),
            (" https://weather.example.com/ ", "https://weather.example.com:443", ""),
            ("HTTPS://Weather.Example.com:8443/meteo/v1/", "https://weather.example.com:8443/meteo", ""),
            ("http://weather.example.com", "https://weather.example.com:443", ""),
            ("192.168.1.20:8080", "http://192.168.1.20:8080", ""),
            ("http://nas/v1/forecast", "http://nas:80", ""),
            ("localhost:8080", "http://localhost:8080", ""),
            ("https://nas.local", "https://nas.local:443", ""),
            ("https://customer-api.open-meteo.com/v1/forecast?latitude=1&longitude=2&hourly=rain&timezone=auto&apikey=abc123",
                "https://customer-api.open-meteo.com:443", "&apikey=abc123"),
            ("https://customer-api.open-meteo.com?apikey=abc123#top", "https://customer-api.open-meteo.com:443", "&apikey=abc123"),
        ] {
            assert_eq!(asked(typed), format!("{server}/v1/forecast{query}{key}"), "{typed}");
        }
        for (typed, start) in [
            ("api.met.no", "https://api.met.no:443/weatherapi/locationforecast/2.0/complete"),
            ("https://api.met.no/weatherapi/locationforecast/2.0/compact?lat=60&lon=11", "https://api.met.no:443/weatherapi/locationforecast/2.0/complete"),
            ("https://example.com/yr/locationforecast/2.0/", "https://example.com:443/yr/locationforecast/2.0/complete"),
        ] {
            assert_eq!(asked(typed), format!("{start}?lat=53.80&lon=-1.55"), "{typed}");
        }
    }

    #[test]
    fn refuses_what_is_no_address() {
        for bad in [
            "weather", "my weather", "ftp://example.com", "https://", "https:///v1", "example.com:0", "example.com:99999",
            "https://user:pass@example.com", "exa mple.com", "https://münchen.de", "a..b", "https://[::1]/", "file:///c:/x",
            "https://example.com/\r\nHost: x", "://", "?", "#", ":",
        ] {
            assert_eq!(Source::read(bad), None, "{bad}");
        }
        assert_eq!(Source::read(&"a.".repeat(600)), None);
        assert_eq!(Source::read("  "), Some(Source::Standard));
    }

    #[test]
    fn a_key_goes_only_to_its_own_service_and_never_shows() {
        let paid = Source::read("https://customer-api.open-meteo.com?apikey=abc123").unwrap();
        assert_eq!(paid.name(), "customer-api.open-meteo.com");
        let air = paid.air(&LEEDS).unwrap();
        assert_eq!(air.host, "customer-air-quality-api.open-meteo.com");
        assert!(air.path.ends_with("&apikey=abc123"));
        let usual = paid.stand_in();
        assert_eq!(usual, Source::Standard);
        assert!(!usual.air(&LEEDS).unwrap().path.contains("abc123"));
        assert_eq!(usual.air(&LEEDS).unwrap().host, "air-quality-api.open-meteo.com");
        assert!(Source::Backup.air(&LEEDS).is_none());
        assert_eq!(Source::read("nas:8080").unwrap().air(&LEEDS).unwrap().host, "nas");
    }

    #[test]
    fn an_old_or_foreign_answer_is_no_forecast() {
        let meteo = include_str!("testdata/forecast.json");
        let start = serde_json::from_str::<Value>(meteo).unwrap()["hourly"]["time"][0].as_f64().unwrap();
        assert!(understand(meteo, start + 3600.0).is_ok());
        for (body, now) in [(meteo, start + 1e7), (meteo, start - 1e6), ("<html>", start), ("{}", start),
            (r#"{"properties":{"timeseries":[]}}"#, start), (r#"{"properties":{"timeseries":[{}]}}"#, start)] {
            assert!(understand(body, now).is_err());
        }
    }
}
