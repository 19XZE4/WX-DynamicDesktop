//! Local weather and location. Owner: stage 4.
//! Network and location calls belong on their own thread: the functions here are called
//! from the drawing loop and must return at once. Placeholder: fair weather, fixed place.

use crate::settings::Settings;
use crate::state::Conditions;

pub struct Live;

impl Live {
    /// Called at startup, and again whenever the settings change.
    pub fn start(_settings: &Settings) -> Live {
        Live
    }

    /// Best known location. Before there is one, a sensible guess.
    pub fn place(&self) -> crate::state::Place {
        crate::state::Place { latitude: 40.0, longitude: -75.0 }
    }

    /// The forecast for this moment, already interpolated between hours.
    pub fn conditions(&self, _unix: f64) -> Conditions {
        Conditions {
            cloud_low: 0.3,
            cloud_high: 0.3,
            wind_speed: 4.0,
            wind_from: 270.0,
            ..Default::default()
        }
    }
}

/// Stand-in until the weather part lands.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

pub fn search(query: &str) -> Result<Vec<Place>, String> {
    Ok(vec![Place { name: format!("{query}, Test Country"), latitude: 51.0, longitude: 4.0 }])
}
