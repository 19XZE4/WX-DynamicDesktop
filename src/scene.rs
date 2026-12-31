//! What the drawing needs to know about the world. Plain data, shared by every part:
//! live weather fills it in, the sky and the effects draw from it.

/// The weather overhead. The default is a calm, clear sky.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    /// Fraction of the sky covered at each height, 0 to 1.
    pub cloud_low: f32,
    pub cloud_mid: f32,
    pub cloud_high: f32,
    /// 0 at 5 km visibility, 1 at 200 m or less.
    pub fog: f32,
    /// 0 none, 0.7 a thunderstorm, 1 a severe one.
    pub thunder: f32,
    /// mm per hour, drizzle and showers included. Drizzle is about 0.1, heavy rain 8 or more.
    pub rain: f32,
    /// mm of melted water per hour; 1 is already moderate snow.
    pub snow: f32,
    /// m/s at 10 m.
    pub wind: f32,
    /// Direction the wind blows from, degrees clockwise from north.
    pub wind_from: f32,
}

/// One moment at one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// Seconds since 1970, UTC. Decides where the sun, moon and stars are.
    pub unix: f64,
    /// Degrees, north and east positive.
    pub latitude: f64,
    pub longitude: f64,
    /// Animation clock in seconds. Runs at normal speed even when `unix` is sped up.
    pub seconds: f64,
    pub weather: Weather,
}

/// The light of the sky, worked out by `sky::light`, for whatever is drawn over it.
/// Colours are display (sRGB) values from 0 to 1. Positions are fractions of the screen,
/// y down, and keep moving smoothly when they are off screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkyLight {
    pub sun: [f32; 2],
    pub moon: [f32; 2],
    /// Degrees above the horizon.
    pub sun_altitude: f32,
    pub moon_altitude: f32,
    /// 0 when the moon is new, down or washed out by daylight; 1 for a high full moon at night.
    pub moonlight: f32,
    /// 0 night to 1 day.
    pub day: f32,
    /// The background gradient, weather already included.
    pub top: [f32; 3],
    pub middle: [f32; 3],
    pub horizon: [f32; 3],
    /// Direct light on clouds, and the shade on the side turned away from it.
    pub direct: [f32; 3],
    pub shadow: [f32; 3],
}
