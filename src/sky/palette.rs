//! The colours of the sky by the height of the sun, matched by eye and by sampled pixels
//! to pictures of Apple's Weather backgrounds.

pub type Rgb = [f32; 3];

/// Where the four gradient colours sit, from the top of the screen to the bottom.
pub const HEIGHTS: [f32; 4] = [0.0, 0.37, 0.68, 1.0];

struct Key {
    altitude: f32,
    evening: [u32; 4],
    morning: [u32; 4],
}

const fn both(altitude: f32, c: [u32; 4]) -> Key {
    Key { altitude, evening: c, morning: c }
}

const KEYS: [Key; 10] = [
    both(-18.0, [0x080A1E, 0x181A33, 0x262A48, 0x324366]),
    Key {
        altitude: -12.0,
        evening: [0x0C1029, 0x1D1F3E, 0x333357, 0x4B4A74],
        morning: [0x0B122D, 0x1B2445, 0x303C64, 0x47587F],
    },
    Key {
        altitude: -7.0,
        evening: [0x1B2148, 0x36375F, 0x5C4F78, 0x8C6672],
        morning: [0x182750, 0x2F3F70, 0x565F90, 0x937F9A],
    },
    Key {
        altitude: -3.5,
        evening: [0x2C3563, 0x51527F, 0x806A85, 0xB97C69],
        morning: [0x294274, 0x4C6295, 0x8482A5, 0xCE9C94],
    },
    Key {
        altitude: 0.0,
        evening: [0x335086, 0x656C98, 0xAE8084, 0xEC9A62],
        morning: [0x335C95, 0x6580AC, 0xB49BA8, 0xF2B78C],
    },
    Key {
        altitude: 4.0,
        evening: [0x2F609B, 0x6085AE, 0xB3A29B, 0xF3BD82],
        morning: [0x3068A3, 0x648FB9, 0xB0B2BA, 0xF2CFA4],
    },
    both(10.0, [0x28649E, 0x447EB4, 0x7BA3C6, 0xC2C8C4]),
    both(20.0, [0x215F98, 0x3876B2, 0x5D92C8, 0x86B0D4]),
    both(35.0, [0x1D5C94, 0x3472AF, 0x5189C5, 0x659DD1]),
    both(90.0, [0x1A5A96, 0x3072B4, 0x4B88C9, 0x639ED6]),
];

pub fn sky(altitude: f32, morning: f32) -> [Rgb; 4] {
    let altitude = altitude.clamp(KEYS[0].altitude, KEYS[KEYS.len() - 1].altitude);
    let next = KEYS.iter().position(|k| k.altitude >= altitude).unwrap().max(1);
    let (a, b) = (&KEYS[next - 1], &KEYS[next]);
    let t = (altitude - a.altitude) / (b.altitude - a.altitude);
    std::array::from_fn(|i| {
        let of = |k: &Key| blend(oklab(hex(k.evening[i])), oklab(hex(k.morning[i])), morning);
        from_oklab(blend(of(a), of(b), t))
    })
}

/// The sun's own colour: white overhead, gold and then orange on the way down.
pub fn sunlight(altitude: f32) -> Rgb {
    ramp(altitude, &[(-4.0, 0xF07848), (0.0, 0xFF9A52), (6.0, 0xFFC98A), (18.0, 0xFFEBCF), (40.0, 0xFFF8EC)])
}

/// What that light looks like on a cloud, which also collects the colour of the sky.
pub fn cloud_light(altitude: f32, morning: f32) -> Rgb {
    let evening = ramp(altitude, &[(-8.0, 0x6A5C80), (-3.0, 0xB98084), (1.0, 0xF3A57E), (8.0, 0xFFDDB8), (20.0, 0xFFFAF2)]);
    let dawn = ramp(altitude, &[(-8.0, 0x65688F), (-3.0, 0xC2949F), (1.0, 0xF8B9A0), (8.0, 0xFFE5CC), (20.0, 0xFFFAF2)]);
    blend(evening, dawn, morning)
}

fn ramp(x: f32, stops: &[(f32, u32)]) -> Rgb {
    let next = stops.iter().position(|s| s.0 >= x).unwrap_or(stops.len() - 1).max(1);
    let (a, b) = (stops[next - 1], stops[next]);
    blend(hex(a.1), hex(b.1), ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0))
}

fn hex(c: u32) -> Rgb {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8].map(|v| v as f32 / 255.0)
}

fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

pub fn luminance(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

// Oklab keeps blends between blue and orange from passing through mud.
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
