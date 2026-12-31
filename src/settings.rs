//! What the person can choose, and saving it. Owner: stage 5.
//! Placeholder: defaults only, nothing saved.

use crate::state::Place;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// A city picked by hand. None means ask Windows for the location.
    pub place: Option<Place>,
}

impl Settings {
    pub fn load() -> Settings {
        Settings::default()
    }
}
