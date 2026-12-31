//! The colours of the sky by the height of the sun, matched to pixels sampled from
//! recordings of Apple's Weather backgrounds (iOS 15, 17 and iPadOS 27).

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

const KEYS: [Key; 11] = [
    both(-18.0, [0x080918, 0x181A30, 0x23273F, 0x2D3C5E]),
    Key {
        altitude: -11.0,
        evening: [0x15193A, 0x262A4C, 0x3C3A58, 0x574A62],
        morning: [0x192441, 0x2A304F, 0x474162, 0x71547A],
    },
    Key {
        altitude: -7.5,
        evening: [0x212850, 0x363A63, 0x54496C, 0x7C5A66],
        morning: [0x203256, 0x3B4570, 0x635579, 0x94657A],
    },
    Key {
        altitude: -4.0,
        evening: [0x364477, 0x565C8D, 0x856F8C, 0xB67C62],
        morning: [0x27406F, 0x505A8D, 0x7E698D, 0xB06C74],
    },
    Key {
        altitude: 0.0,
        evening: [0x36588F, 0x68739D, 0xA9888E, 0xE49A69],
        morning: [0x305892, 0x6079A9, 0xA58C9F, 0xE59F8A],
    },
    Key {
        altitude: 4.0,
        evening: [0x2A5692, 0x5F82AF, 0xA5A6A9, 0xEEC094],
        morning: [0x285693, 0x5A81B5, 0x9DA5B8, 0xEAC9AF],
    },
    both(8.5, [0x1C4C88, 0x4476B2, 0x7698C3, 0xBFC9D4]),
    both(13.0, [0x1D5293, 0x366BAB, 0x6093C8, 0xA0C0E4]),
    both(21.0, [0x1D5496, 0x2E69AC, 0x4D86C5, 0x82AEDC]),
    both(35.0, [0x1F5796, 0x2D68AA, 0x4583C7, 0x649EDF]),
    both(90.0, [0x1E5898, 0x2B69AE, 0x4384CB, 0x5C9BE0]),
];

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
