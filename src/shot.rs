//! `--render out.bmp [key=value ...]`: draws one frame to a file, without a window.
//! `--render @list.txt`: the same for every line of a file, much faster than one by one.
//! For checking the picture from scripts. Owner: the skeleton.
//!
//! Keys: width, height, time, unix, lat, lon, sun (altitude in degrees, overrides the
//! clock), quality (0 full to 4 softest, see quality.rs), scene (0 night to 8 dusk, shows only that one), left (where the picture starts in the
//! row of sky, in heights, as if next to a 16:9 main monitor), ground (0 to 1), drift,
//! air (how far fog has moved, 0 to 10), lightning (0 for no flashes), and every field of `Conditions`.

use crate::render::Renderer;
use crate::span::View;
use crate::state::{Conditions, Place, Scene};

pub fn run(args: &[String]) -> Result<(), String> {
    let (path, options) = args.split_first().ok_or("--render needs a file name")?;
    let renderer = Renderer::new().map_err(|e| e.to_string())?;
    let Some(list) = path.strip_prefix('@') else { return draw(&renderer, path, options) };
    let list = std::fs::read_to_string(list).map_err(|e| e.to_string())?;
    for line in list.lines() {
        let words: Vec<String> = line.split_whitespace().map(String::from).collect();
        if let Some((path, options)) = words.split_first() {
            draw(&renderer, path, options)?;
        }
    }
    Ok(())
}

fn draw(renderer: &Renderer, path: &str, options: &[String]) -> Result<(), String> {
    let (mut width, mut height) = (1280u32, 720u32);
    let (mut time, mut unix, mut sun) = (10.0f32, 1_782_057_600.0f64, None);
    let mut place = Place { latitude: 40.0, longitude: -75.0 };
    let (mut scene_only, mut quality) = (None, 0);
    let (mut drift, mut air, mut lightning) = (None, None, true);
    let mut view = View::default();
    let mut ground = 1.0f32;
    let mut c = Conditions::default();
    for option in options {
        let (key, value) = option.split_once('=').ok_or(format!("expected key=value: {option}"))?;
        let v: f64 = value.parse().map_err(|_| format!("not a number: {option}"))?;
        let f = v as f32;
        match key {
            "width" => width = v as u32,
            "height" => height = v as u32,
            "time" => time = f,
            "unix" => unix = v,
            "lat" => place.latitude = v,
            "lon" => place.longitude = v,
            "sun" => sun = Some(f),
            "drift" => drift = Some([f, 0.0]),
            "air" => air = Some(f),
            "lightning" => lightning = v != 0.0,
            "ground" => ground = f,
            "quality" => quality = v as usize,
            "scene" => scene_only = Some(v as usize),
            "left" => view = View { left: f, main: Some([16.0 / 9.0, 1.0]) },
            "cloud_low" => c.cloud_low = f,
            "cloud_mid" => c.cloud_mid = f,
            "cloud_high" => c.cloud_high = f,
            "fog" => c.fog = f,
            "haze" => c.haze = f,
            "smoke" => c.smoke = f,
            "dust" => c.dust = f,
            "rain" => c.rain = f,
            "snow" => c.snow = f,
            "thunder" => c.thunder = f,
            "wind_speed" => c.wind_speed = f,
            "wind_from" => c.wind_from = f,
            _ => return Err(format!("unknown key: {key}")),
        }
    }
    let mut celestial = crate::astro::celestial(unix, place);
    if let Some(altitude) = sun {
        let r = altitude.to_radians();
        celestial.sun_altitude = altitude;
        celestial.sun = [0.35 * r.cos(), r.sin(), 0.937 * r.cos()];
        celestial.scenes = crate::sky::scenes::shares(altitude, -0.35 * r.cos());
    }
    if let Some(only) = scene_only {
        celestial.scenes = std::array::from_fn(|i| (i == only) as u8 as f32);
    }
    let wind = crate::state::screen_wind(&c, celestial.morning_on_left);
    let scene = Scene { time, celestial, weather: c, drift: drift.unwrap_or([wind[0] * time, wind[1] * time]),
        air: air.unwrap_or_else(|| crate::state::move_air(0.0, &c, time)), lightning, ground, view };

    renderer.set_quality(quality);
    let (width, height) = renderer.quality().picture_size((width, height));
    let bgra = renderer.image(width, height, &scene).map_err(|e| e.to_string())?;
    std::fs::write(path, bmp(width, height, &bgra)).map_err(|e| e.to_string())
}

/// 32-bit BMP, top row first.
fn bmp(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(54 + bgra.len());
    out.extend(b"BM");
    out.extend((54 + bgra.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    out.extend((-(height as i32)).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0; 24]);
    out.extend(bgra);
    out
}
