//! The colours of the sky by the height of the sun, matched to pixels sampled from
//! recordings of Apple's Weather backgrounds (iOS 15, 17 and iPadOS 27).

pub type Rgb = [f32; 3];

/// Where the four gradient colours sit, from the top of the screen to the bottom.
pub const HEIGHTS: [f32; 4] = [0.0, 0.37, 0.68, 1.0];

/// The sky behind closed cloud, by night, in low sun and by day, matched to Apple's in the
/// same weather. `wet` and `snow` say what falls, from 0 to 1; `heavy` is 1 in heavy rain
/// and storms. In low sun Apple's rain is as dark as at night, and dry cloud is still light.
pub fn overcast(day: f32, wet: f32, heavy: f32, snow: f32) -> [Rgb; 4] {
    type Times = [[u32; 4]; 3];
    const DRY: Times = [
        [0x262C38, 0x1F2631, 0x1D232F, 0x262E42],
        [0x7A8EA1, 0x738A9E, 0x7389A0, 0x7C8E9E],
        [0x73808F, 0x6A7888, 0x667686, 0x5E6C7C],
    ];
    const RAIN: Times = [
        [0x2C3649, 0x293345, 0x253146, 0x203046],
        [0x2C3649, 0x293345, 0x253146, 0x203046],
        [0x6E7F93, 0x67788C, 0x5C6C80, 0x3F4E62],
    ];
    const HEAVY: Times = [
        [0x343845, 0x2F323F, 0x2F313D, 0x353B4A],
        [0x343845, 0x2F323F, 0x2F313D, 0x353B4A],
        [0x4E6070, 0x3A4A57, 0x314050, 0x2B3B50],
    ];
    // No recording of snow at night was found.
    const SNOW: Times = [
        [0x2A3246, 0x262E42, 0x262F45, 0x2A344C],
        [0x607699, 0x566C8C, 0x4C6486, 0x475D7F],
        [0x98AFCD, 0x7890AE, 0x6C849F, 0x527092],
    ];
    let low = (day / 0.45).min(1.0);
    let high = ((day - 0.45) / 0.40).clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        let at = |times: &Times| blend(blend(hex(times[0][i]), hex(times[1][i]), low), hex(times[2][i]), high);
        let rain = blend(at(&RAIN), at(&HEAVY), heavy);
        blend(blend(at(&DRY), at(&SNOW), snow), rain, wet)
    })
}

/// The sky below broken cloud in the evening: periwinkle over copper at sunset, and later
/// violet that lightens to clay.
pub fn under_cloud(day: f32) -> [Rgb; 4] {
    const DUSK: [u32; 4] = [0x161C3C, 0x333A60, 0x4A4768, 0x6E5668];
    const SUNSET: [u32; 4] = [0x3A4E86, 0x5C71A5, 0x958CA2, 0xBE8468];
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
