//! The colours of the sky by the height of the sun, matched to pixels sampled from
//! recordings of Apple's Weather backgrounds (iOS 15, 17 and iPadOS 27). They are in the recordings'
//! brightness: `as_on_screen` in shaders/common.hlsl turns them into what a screen shows.

pub type Rgb = [f32; 3];

/// Where the four gradient colours sit, from the top of the screen to the bottom.
pub const HEIGHTS: [f32; 4] = [0.0, 0.37, 0.68, 1.0];

/// The sky behind closed cloud, by night, in low sun and by day, matched to Apple's in the
/// same weather. `wet` and `snow` say what falls, from 0 to 1; `heavy` is 1 in heavy rain
/// and storms, `storm` in storms alone: by day those are bluer. In low sun Apple's rain is nearly as dark as at night, but dry cloud is
/// lighter than by day.
pub fn overcast(day: f32, wet: f32, heavy: f32, storm: f32, snow: f32) -> [Rgb; 4] {
    type Times = [[u32; 4]; 3];
    const DRY: Times = [
        [0x161F2F, 0x131A24, 0x101420, 0x151C30],
        [0x83A1B4, 0x8DA7BA, 0x97ADBF, 0xA5B7C2],
        [0x5B6577, 0x545F6D, 0x4D5664, 0x45505B],
    ];
    const RAIN: Times = [
        [0x0A0F1D, 0x0B1020, 0x0D1627, 0x112032],
        [0x2E3646, 0x293446, 0x273245, 0x202F45],
        [0x5D6D82, 0x57677C, 0x48586D, 0x354355],
    ];
    // The one in low sun is from a slide of Apple's: Paris, 45 minutes after sunset in June.
    const HEAVY: Times = [
        [0x1E272F, 0x10171D, 0x0A1016, 0x181E28],
        [0x262A37, 0x21232E, 0x20222E, 0x262935],
        [0x3E4A56, 0x303A44, 0x232B34, 0x28313C],
    ];
    const STORM_BY_DAY: [u32; 4] = [0x4E5D6B, 0x344150, 0x23303F, 0x273645];
    const SNOW: Times = [
        [0x2B3448, 0x2A3347, 0x27344A, 0x26354A],
        [0x6B809F, 0x607692, 0x556C87, 0x556C88],
        [0x7B94B5, 0x67809D, 0x546D88, 0x576F8D],
    ];
    let low = (day / 0.45).min(1.0);
    let high = ((day - 0.45) / 0.40).clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        let at = |times: &Times| blend(blend(hex(times[0][i]), hex(times[1][i]), low), hex(times[2][i]), high);
        let heavier = blend(at(&HEAVY), hex(STORM_BY_DAY[i]), high * storm);
        let rain = blend(at(&RAIN), heavier, heavy);
        blend(blend(at(&DRY), at(&SNOW), snow), rain, wet)
    })
}

/// The blue sky by the height of the sun, in degrees. It is deep blue under a high sun and
/// paler below as the sun sinks, in the last two hours before sunset (`evening` 1) almost to
/// cream. Broken cloud changes nothing: in one recording clear, partly cloudy and mostly cloudy
/// are within 1 of 255 of each other. Fitted at 37 degrees and more, at 30, about 15, and 8.
pub fn daylight(altitude: f32, evening: f32) -> [Rgb; 4] {
    const HIGH: [u32; 4] = [0x054486, 0x1C5EA6, 0x387CC5, 0x5398E2];
    const HALF: [u32; 4] = [0x05448A, 0x2466A9, 0x4C84C1, 0x6FA4DE];
    const LOW: [u32; 4] = [0x06448A, 0x2365A7, 0x5890C6, 0x9BBFE2];
    const LATE: [u32; 4] = [0x20579D, 0x3D6FAE, 0x7B9AC1, 0xD7CDC3];
    let up = |from: f32, to: f32| ((altitude - from) / (to - from)).clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        let low = blend(hex(LOW[i]), hex(LATE[i]), evening * (1.0 - up(9.0, 18.0)));
        blend(blend(low, hex(HALF[i]), up(15.0, 30.0)), hex(HIGH[i]), up(30.0, 38.0))
    })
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
