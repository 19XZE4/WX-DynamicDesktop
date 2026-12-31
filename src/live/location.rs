//! Where the PC is: from Windows if the person allows it, otherwise a rough guess that is
//! only good enough to put the sun in about the right part of the sky.

use crate::state::Place;

pub enum Found {
    At(Place),
    /// The person, or Windows itself, said no.
    Denied,
    Failed(String),
}

/// Waits for Windows, and the first time for the person to answer its question.
#[cfg(windows)]
pub fn find() -> Found {
    use std::time::Duration;
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};

    let run = || -> windows::core::Result<Found> {
        if Geolocator::RequestAccessAsync()?.join()? == GeolocationAccessStatus::Denied {
            return Ok(Found::Denied);
        }
        // Default accuracy: Wi-Fi or network position, without waking a GPS.
        let span = |seconds| Duration::from_secs(seconds).try_into().unwrap();
        let position = Geolocator::new()?
            .GetGeopositionAsyncWithAgeAndTimeout(span(3600), span(30))?
            .join()?
            .Coordinate()?
            .Point()?
            .Position()?;
        Ok(Found::At(Place { latitude: position.Latitude, longitude: position.Longitude }))
    };
    run().unwrap_or_else(|error| {
        const E_ACCESSDENIED: i32 = 0x80070005u32 as i32;
        if error.code().0 == E_ACCESSDENIED {
            Found::Denied
        } else {
            Found::Failed(error.to_string())
        }
    })
}

#[cfg(not(windows))]
pub fn find() -> Found {
    Found::Failed("no location service for this system yet".into())
}

/// Latitude of the country set in Windows, and longitude from the time zone.
#[cfg(windows)]
pub fn guess() -> Place {
    use windows::Win32::Globalization::{GetGeoInfoW, GetUserGeoID, GEOCLASS_NATION, GEO_LATITUDE};
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

    unsafe {
        let mut text = [0u16; 32];
        let len = GetGeoInfoW(GetUserGeoID(GEOCLASS_NATION), GEO_LATITUDE, Some(&mut text), 0);
        let latitude = String::from_utf16_lossy(&text[..(len.max(1) - 1) as usize])
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|l: &f64| l.abs() <= 90.0)
            .unwrap_or(40.0);
        // Bias is minutes behind UTC, and the sun crosses one degree every four minutes.
        let mut zone = TIME_ZONE_INFORMATION::default();
        GetTimeZoneInformation(&mut zone);
        let longitude = (-zone.Bias as f64 / 4.0).clamp(-180.0, 180.0);
        Place { latitude, longitude }
    }
}

#[cfg(not(windows))]
pub fn guess() -> Place {
    Place { latitude: 40.0, longitude: 0.0 }
}
