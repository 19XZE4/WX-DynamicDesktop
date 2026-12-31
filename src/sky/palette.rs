//! The colours of the sky by the height of the sun, matched to pixels sampled from
//! recordings of Apple's Weather backgrounds (iOS 15, 17 and iPadOS 27).

pub type Rgb = [f32; 3];

/// Where the four gradient colours sit, from the top of the screen to the bottom.
pub const HEIGHTS: [f32; 4] = [0.0, 0.37, 0.68, 1.0];

/// The sky behind closed cloud, which barely changes from top to bottom.
/// `heavy` is 1 in heavy rain and storms.
pub fn overcast(day: f32, heavy: f32) -> [Rgb; 4] {
    const DAY: [u32; 4] = [0x66758A, 0x566881, 0x4E627D, 0x475976];
    const DAY_HEAVY: [u32; 4] = [0x4E5E72, 0x405063, 0x384759, 0x303D4F];
    const NIGHT: [u32; 4] = [0x222536, 0x24293C, 0x252A3F, 0x252D44];
    const NIGHT_HEAVY: [u32; 4] = [0x2E3342, 0x2A303F, 0x283040, 0x2A3446];
    std::array::from_fn(|i| {
        let night = blend(hex(NIGHT[i]), hex(NIGHT_HEAVY[i]), heavy);
        blend(night, blend(hex(DAY[i]), hex(DAY_HEAVY[i]), heavy), day)
    })
}

/// The sky below broken cloud while the sun is low: indigo, with dusty pink at the bottom.
pub fn under_cloud(day: f32) -> [Rgb; 4] {
    const DUSK: [u32; 4] = [0x1C2146, 0x262A58, 0x2C2F62, 0x4A3F6A];
    const SUNSET: [u32; 4] = [0x3A4680, 0x4A5A9C, 0x6470AA, 0xA88796];
    std::array::from_fn(|i| blend(hex(DUSK[i]), hex(SUNSET[i]), (day / 0.45).min(1.0)))
}

pub fn hex(c: u32) -> Rgb {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8].map(|v| v as f32 / 255.0)
}

/// Mixed in Oklab, which keeps blends between blue and orange from passing through mud.
pub fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    if t >= 1.0 {
        return b;
    }
    let (a, b) = (oklab(a), oklab(b));
    from_oklab(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
}

fn oklab(c: Rgb) -> Rgb {
    let [r, g, b] = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let l = (0.41222147 * r + 0.53633254 * g + 0.05144600 * b).cbrt();
    let m = (0.21190350 * r + 0.68069955 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171884 * g + 0.62997870 * b).cbrt();
    [
        0.21045426 * l + 0.79361779 * m - 0.00407205 * s,
        1.97799850 * l - 2.42859221 * m + 0.45059371 * s,
        0.02599040 * l + 0.78277177 * m - 0.80876580 * s,
    ]
}

fn from_oklab(c: Rgb) -> Rgb {
    let l = (c[0] + 0.39633778 * c[1] + 0.21580376 * c[2]).powi(3);
    let m = (c[0] - 0.10556135 * c[1] - 0.06385417 * c[2]).powi(3);
    let s = (c[0] - 0.08948418 * c[1] - 1.29148555 * c[2]).powi(3);
    [
        4.07674166 * l - 3.30771159 * m + 0.23096993 * s,
        -1.26843800 * l + 2.60975740 * m - 0.34131940 * s,
        -0.00419609 * l - 0.70341861 * m + 1.70761470 * s,
    ]
    .map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    })
}
