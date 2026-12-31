//! What the person can choose, and saving it. Owner: stage 5.
//! Placeholder: defaults only, nothing saved.

use crate::state::Place;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// A city picked by hand. None means ask Windows for the location.
    pub place: Option<Place>,
    /// Whether storms may flash.
    pub lightning: bool,
}

impl Settings {
    pub fn load() -> Settings {
        Settings { place: None, lightning: true }
    }
}
