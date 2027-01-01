//! What the parts tell each other. Plain data, no Windows, so it can be tested anywhere.
//! Owner: the skeleton. Ask before changing a field that another part reads.

use crate::span::View;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub latitude: f64,
    /// Degrees, east positive.
    pub longitude: f64,
}

/// The weather at one moment. Made by `live`, drawn by the shaders.
/// Amounts run from 0 (none) to 1 (as much as there gets).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Conditions {
    pub cloud_low: f32,
    pub cloud_mid: f32,
    pub cloud_high: f32,
    pub fog: f32,
    /// Dry air that hides the distance: pale grey haze, smoke with the sun showing through,
    /// and brown dust. At most one of these and `fog` is strong at a time.
    pub haze: f32,
    pub smoke: f32,
    pub dust: f32,
    pub rain: f32,
    pub snow: f32,
    pub thunder: f32,
    /// How much of the rain comes down as sleet, 0 to 1. The sky takes it for rain.
    pub sleet: f32,
    /// Balls of ice, which take the place of the rain they come with.
    pub hail: f32,
    /// Metres per second.
    pub wind_speed: f32,
    /// Degrees the wind blows from: 0 north, 90 east.
    pub wind_from: f32,
}

impl Conditions {
    /// `t` = 0 gives self, 1 gives `to`.
    pub fn mix(&self, to: &Conditions, t: f32) -> Conditions {
        let m = |a: f32, b: f32| a + (b - a) * t;
        // The short way round the compass.
        let turn = (to.wind_from - self.wind_from + 540.0).rem_euclid(360.0) - 180.0;
        Conditions {
            cloud_low: m(self.cloud_low, to.cloud_low),
            cloud_mid: m(self.cloud_mid, to.cloud_mid),
            cloud_high: m(self.cloud_high, to.cloud_high),
            fog: m(self.fog, to.fog),
            haze: m(self.haze, to.haze),
            smoke: m(self.smoke, to.smoke),
            dust: m(self.dust, to.dust),
            rain: m(self.rain, to.rain),
            snow: m(self.snow, to.snow),
            thunder: m(self.thunder, to.thunder),
            sleet: m(self.sleet, to.sleet),
            hail: m(self.hail, to.hail),
            wind_speed: m(self.wind_speed, to.wind_speed),
            wind_from: (self.wind_from + turn * t).rem_euclid(360.0),
        }
    }
}

impl Conditions {
    /// The nearest weather that can be drawn. One value that is not a number would otherwise
    /// stay in the fade, and in how far the clouds have moved, until the app is restarted.
    pub fn drawable(&self) -> Conditions {
        let within = |v: f32, most: f32| if v.is_nan() { 0.0 } else { v.clamp(0.0, most) };
        let amount = |v: f32| within(v, 1.0);
        Conditions {
            cloud_low: amount(self.cloud_low),
            cloud_mid: amount(self.cloud_mid),
            cloud_high: amount(self.cloud_high),
            fog: amount(self.fog),
            haze: amount(self.haze),
            smoke: amount(self.smoke),
            dust: amount(self.dust),
            rain: amount(self.rain),
            snow: amount(self.snow),
            thunder: amount(self.thunder),
            sleet: amount(self.sleet),
            hail: amount(self.hail),
            // Stronger than any wind ever measured.
            wind_speed: within(self.wind_speed, 120.0),
            wind_from: if self.wind_from.is_finite() { self.wind_from.rem_euclid(360.0) } else { 0.0 },
        }
    }

    fn amounts(&self) -> [f32; 12] {
        let c = self;
        [
            c.cloud_low, c.cloud_mid, c.cloud_high, c.fog, c.haze, c.smoke, c.dust, c.rain, c.snow,
            c.thunder, c.sleet, c.hail,
        ]
    }

    /// Whether a person would say that the weather has changed. The forecast runs on from hour
    /// to hour, so there is a small difference nearly all the time.
    fn differs(&self, to: &Conditions) -> bool {
        let falls = |c: &Conditions| [c.rain, c.snow, c.thunder, c.hail];
        let begins_or_ends = |(a, b): (f32, f32)| a.min(b) < 0.005 && a.max(b) > 0.02;
        falls(self).into_iter().zip(falls(to)).any(begins_or_ends)
            || self.amounts().into_iter().zip(to.amounts()).any(|(a, b)| (a - b).abs() > 0.15)
    }

    /// Moves each amount up to `most` further towards `to`, stopping there.
    fn finish(&mut self, to: &Conditions, most: f32) {
        let close = |now: &mut f32, to: f32| *now += (to - *now).clamp(-most, most);
        close(&mut self.cloud_low, to.cloud_low);
        close(&mut self.cloud_mid, to.cloud_mid);
        close(&mut self.cloud_high, to.cloud_high);
        close(&mut self.fog, to.fog);
        close(&mut self.haze, to.haze);
        close(&mut self.smoke, to.smoke);
        close(&mut self.dust, to.dust);
        close(&mut self.rain, to.rain);
        close(&mut self.snow, to.snow);
        close(&mut self.thunder, to.thunder);
        close(&mut self.sleet, to.sleet);
        close(&mut self.hail, to.hail);
    }
}

/// Where things are in the sky. Made by `astro`, drawn by shaders/sky.hlsl.
/// Directions are unit vectors: x right of view, y up, z into the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Celestial {
    pub sun: [f32; 3],
    /// Degrees above the horizon.
    pub sun_altitude: f32,
    /// The share of each scene showing, in the order of `sky::scenes::NAMES`. Adds up to 1.
    pub scenes: [f32; crate::sky::scenes::COUNT],
    /// True north of the equator, where the view faces south.
    pub morning_on_left: bool,
    pub moon: [f32; 3],
    /// 0 new, 0.5 full, 1 new again.
    pub moon_phase: f32,
}

/// Everything needed to draw one frame.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    /// Seconds of animation, not clock time.
    pub time: f32,
    pub celestial: Celestial,
    pub weather: Conditions,
    pub drift: [f32; 2],
    /// How fast `drift` moves, a second: see [`WIND`].
    pub wind: [f32; 2],
    /// How far the banks in fog, haze, smoke and dust have moved, and the thin sheet that
    /// crosses them: 0 to `AIR_TURN`.
    pub air: [f32; 2],
    /// How brightly storms may flash, 0 to 1. None in a picture that stands still.
    pub lightning: f32,
    /// How much of that is for the strikes that come by the clock, 0 to 1.
    pub by_clock: f32,
    /// Seconds since an extra strike set out, negative for none.
    pub struck: f32,
    /// Which part of the sky the monitor shows.
    pub view: View,
}

/// Where the clouds start: somewhere else on every launch, so that the first sky of the
/// day is not always the same one.
pub fn first_drift() -> [f64; 2] {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    [now.map_or(0.0, |d| (d.as_millis() % 100_000) as f64 / 1000.0), 0.0]
}

/// Where `Scene::air` starts again. shaders/fog.hlsl moves by tenths of it, so nothing jumps.
const AIR_TURN: f32 = 10.0;

/// Moves the banks in fog, haze, smoke and dust on by some seconds, and the thin sheet that
/// crosses them, each at the pace measured from Apple's. Like theirs, they do not follow the wind.
pub fn move_air(air: [f32; 2], c: &Conditions, seconds: f32) -> [f32; 2] {
    let total = c.fog + c.haze + c.smoke + c.dust;
    if total <= 0.0 {
        return air;
    }
    let banks = (c.fog + 0.77 * c.haze + 0.61 * c.smoke + 1.16 * c.dust) / total;
    let wisps = (c.fog + 0.92 * c.haze + 0.85 * c.smoke + 1.54 * c.dust) / total;
    let on = |from: f32, pace: f32| (from + 0.0026 * pace * seconds).rem_euclid(AIR_TURN);
    [on(air[0], banks), on(air[1], wisps)]
}

/// Keeps what is shown moving smoothly towards what is reported.
pub struct Blend {
    shown: Option<Conditions>,
    /// Goes ahead of `shown` to the new weather. Following it, a fade starts gently.
    ahead: Conditions,
    /// Finer than what is drawn, or thousands of small steps would add up to a wrong one.
    pub drift: [f64; 2],
    pub air: [f32; 2],
    change: Option<Change>,
    /// Seconds to go on for after a change.
    linger: f32,
    /// How much of the lightning that strikes by the clock shows, 0 to 1. A change that the
    /// sky moves for has a strike of its own.
    by_clock: f32,
    /// Animation seconds since that one set out.
    struck: Option<f32>,
}

/// From one weather to the next within seconds.
struct Change {
    from: Conditions,
    to: Conditions,
    seconds: f32,
}

/// What the weather shown does about the weather reported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Follow {
    /// Nothing.
    Hold,
    /// Stays, until the difference is clear to see. Then it changes within seconds.
    Change,
    /// The same for when something more important is on the screen: it stops right after that.
    Briefly,
    /// Goes after it over minutes.
    Slowly,
}

impl Default for Blend {
    fn default() -> Blend {
        let drift = first_drift();
        Blend { shown: None, ahead: Conditions::default(), drift, air: [drift[0] as f32 % AIR_TURN; 2], change: None, linger: 0.0, by_clock: 1.0, struck: None }
    }
}

impl Blend {
    /// A quarter of the way there after this many seconds, and nearly all after five times as
    /// many. The start must be slow: a tenth of the rain already gives the sky its colours.
    const PACE: f32 = 60.0;
    /// Every amount closes in by at least this much a second. Without it a fade never ends,
    /// and the last drops of a shower keep falling for hours.
    const LEAST: f32 = 0.0002;
    /// How long a change takes that the sky moves for, and how long it moves on after that
    /// before it slows down.
    const CHANGE: f32 = 5.0;
    const LINGER: f32 = 1.0;
    /// When lightning strikes in a change to a storm: once the sky is dark and at full speed,
    /// and early enough for it to be over when the change is.
    const STRIKE: f32 = 3.7;

    /// The first weather appears at once; later changes fade in. `real` is the time since
    /// the last call, `moving` how much of it was animated: a still sky keeps its clouds
    /// in place but still follows the weather.
    pub fn step(&mut self, target: Conditions, how: Follow, real: f32, moving: f32) -> Conditions {
        let target = target.drawable();
        if how != Follow::Hold {
            self.linger = (self.linger - real).max(0.0);
        }
        let shown = match (self.shown, &mut self.change) {
            (None, _) => {
                self.ahead = target;
                target
            }
            (Some(now), _) if how == Follow::Hold => now,
            (Some(_), Some(change)) => {
                change.seconds += real;
                if change.seconds >= Self::STRIKE && self.struck.is_none() && change.to.thunder > 0.1 {
                    self.struck = Some(0.0);
                }
                let way = (change.seconds / Self::CHANGE).min(1.0);
                let next = change.from.mix(&change.to, way * way * (3.0 - 2.0 * way));
                if way == 1.0 {
                    self.ahead = change.to;
                    self.linger = if how == Follow::Briefly { 0.0 } else { Self::LINGER };
                    self.change = None;
                }
                next
            }
            (Some(now), None) if how != Follow::Slowly => {
                if now.differs(&target) {
                    self.change = Some(Change { from: now, to: target, seconds: 0.0 });
                    self.struck = None;
                }
                self.ahead = now;
                now
            }
            (Some(now), None) => {
                let closer = |from: Conditions, to: &Conditions| {
                    let mut next = from.mix(to, 1.0 - (-real / Self::PACE).exp());
                    next.finish(to, Self::LEAST * real);
                    next
                };
                self.ahead = closer(self.ahead, &target);
                closer(now, &self.ahead)
            }
        };
        self.shown = Some(shown);
        if let Some(age) = &mut self.struck {
            *age += moving;
        }
        if self.change.is_some() {
            self.by_clock = (self.by_clock - real).max(0.0);
        } else if how == Follow::Slowly {
            self.by_clock = (self.by_clock + real).min(1.0);
            self.struck.take_if(|age| *age > 1.5);
        }
        self.drift = drifted(self.drift, WIND, moving);
        self.air = move_air(self.air, &shown, moving);
        shown
    }

    /// Whether a sky at rest has a change to make.
    pub fn outdated(&self, target: Conditions) -> bool {
        self.change.is_none() && self.shown.is_some_and(|shown| shown.differs(&target.drawable()))
    }

    /// Whether the weather is changing within seconds.
    pub fn changing(&self) -> bool {
        self.change.is_some()
    }

    /// Whether the sky has reason to move although it is meant to be at rest.
    pub fn playing(&self) -> bool {
        self.change.is_some() || self.linger > 0.0
    }

    /// The lightning of this moment: `Scene::by_clock` and `Scene::struck`.
    pub fn strikes(&self) -> (f32, f32) {
        (self.by_clock, self.struck.unwrap_or(-1.0))
    }
}

/// Moves the clouds on. Starting over at `DRIFT_END` keeps the numbers small: without it the
/// clouds would move in steps after some days, and then stop. The shaders hide the jump.
pub fn drifted(drift: [f64; 2], wind: [f32; 2], seconds: f32) -> [f64; 2] {
    let on = |i: usize| (drift[i] + (wind[i] * seconds) as f64).rem_euclid(DRIFT_END);
    [on(0), on(1)]
}
const DRIFT_END: f64 = 100.0;

/// How fast the clouds move, in widths of a 16:9 picture per second. Apple's go from right to left
/// at this speed in every weather, whatever the wind does.
pub const WIND: [f32; 2] = [-0.0033, 0.0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_turns_the_short_way() {
        let a = Conditions { wind_from: 350.0, ..Default::default() };
        let b = Conditions { wind_from: 10.0, ..Default::default() };
        assert!(a.mix(&b, 0.5).wind_from.min(360.0 - a.mix(&b, 0.5).wind_from) < 0.01);
    }

    #[test]
    fn clouds_still_move_after_weeks() {
        let wind = WIND;
        for start in [0.001, 50.0, 99.999] {
            let mut drift = [start, 0.0];
            for _ in 0..3000 {
                drift = drifted(drift, wind, 1.0 / 30.0);
                assert!((0.0..=DRIFT_END).contains(&drift[0]));
            }
            let moved = (drift[0] - start + 1.5 * DRIFT_END).rem_euclid(DRIFT_END) - 0.5 * DRIFT_END;
            assert!((moved / (wind[0] as f64 * 100.0) - 1.0).abs() < 0.05, "{start}: {moved}");
        }
    }

    #[test]
    fn first_weather_is_immediate_and_later_weather_fades() {
        let mut blend = Blend::default();
        let rain = Conditions { rain: 1.0, ..Default::default() };
        assert_eq!(blend.step(Conditions::default(), Follow::Slowly, 1.0, 1.0).rain, 0.0);
        let r = blend.step(rain, Follow::Slowly, 1.0, 1.0).rain;
        assert!(r > 0.0 && r < 0.001, "starts gently");
        let mut last = [r; 2];
        for _ in 0..29 {
            let r = blend.step(rain, Follow::Slowly, 1.0, 1.0).rain;
            assert!(r - last[1] > last[1] - last[0], "and gathers pace");
            last = [last[1], r];
        }
        assert!((0.05..0.12).contains(&last[1]), "{last:?}");
        for _ in 0..600 {
            blend.step(rain, Follow::Slowly, 1.0, 1.0);
        }
        assert!(blend.step(rain, Follow::Slowly, 1.0, 1.0).rain > 0.99);
    }

    #[test]
    fn nonsense_does_not_stay_in_the_sky() {
        let good = Conditions { cloud_low: 0.5, wind_speed: 5.0, wind_from: 270.0, ..Default::default() };
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -7.0] {
            let nonsense = Conditions {
                cloud_low: bad, cloud_mid: bad, cloud_high: bad, fog: bad, haze: bad, smoke: bad,
                dust: bad, rain: bad, snow: bad, thunder: bad, sleet: bad, hail: bad, wind_speed: bad, wind_from: bad,
            };
            let mut blend = Blend::default();
            for weather in [nonsense, good, nonsense] {
                let c = blend.step(weather, Follow::Slowly, 1.0, 1.0);
                assert!(c.amounts().iter().all(|v| (0.0..=1.0).contains(v)), "{bad}: {c:?}");
                assert!((0.0..=DRIFT_END).contains(&blend.drift[0]) && blend.air.iter().all(|air| (0.0..=AIR_TURN).contains(air)), "{bad}");
            }
            for _ in 0..3600 {
                blend.step(good, Follow::Slowly, 1.0, 1.0);
            }
            let end = blend.step(good, Follow::Slowly, 1.0, 1.0);
            assert!((end.cloud_low - 0.5).abs() < 1e-3 && end.rain == 0.0, "{bad}: {end:?}");
        }
    }

    #[test]
    fn fog_moves_and_starts_again() {
        let fog = Conditions { fog: 0.5, ..Default::default() };
        let dust = Conditions { dust: 0.5, ..Default::default() };
        assert_eq!(move_air([3.0, 4.0], &Conditions::default(), 60.0), [3.0, 4.0]);
        assert!(move_air([3.0; 2], &dust, 1.0) > move_air([3.0; 2], &fog, 1.0));
        // Small steps must not get lost next to a large number.
        let end = (0..30 * 600).fold([9.0; 2], |air, _| move_air(air, &fog, 1.0 / 30.0));
        assert!(end.iter().all(|end| (end - 0.56).abs() < 0.02), "{end:?}");
    }

    #[test]
    fn a_resting_sky_changes_only_with_the_weather() {
        let cloudy = Conditions { cloud_low: 0.5, wind_speed: 5.0, ..Default::default() };
        let rain = Conditions { cloud_low: 0.9, rain: 0.4, ..cloudy };
        let mut blend = Blend::default();
        let mut run = |target: Conditions, how: Follow, seconds: f32| {
            let (mut before, mut playing) = (None::<Conditions>, 0.0);
            for _ in 0..(seconds * 30.0) as usize {
                let now = blend.step(target, how, 1.0 / 30.0, 0.0);
                if let Some(before) = before {
                    let most = now.amounts().into_iter().zip(before.amounts()).map(|(a, b)| (a - b).abs());
                    assert!(most.fold(0.0, f32::max) < 0.02, "no step");
                }
                playing += blend.playing() as u8 as f32 / 30.0;
                before = Some(now);
            }
            (before.unwrap(), playing)
        };
        assert_eq!(run(cloudy, Follow::Change, 1.0), (cloudy, 0.0));
        // The forecast moves a little: nothing to play for.
        let near = Conditions { cloud_low: 0.6, ..cloudy };
        assert_eq!(run(near, Follow::Change, 60.0), (cloudy, 0.0));
        let (shown, playing) = run(rain, Follow::Change, 60.0);
        assert_eq!(shown.amounts(), rain.amounts());
        assert!((playing - Blend::CHANGE - Blend::LINGER).abs() < 0.1, "{playing}");
        // A full-screen game: afterwards, not meanwhile.
        assert_eq!(run(cloudy, Follow::Hold, 60.0).0, shown);
        assert_eq!(run(cloudy, Follow::Change, 10.0).0.amounts(), cloudy.amounts());
        // A game: just the change.
        let (_, playing) = run(rain, Follow::Briefly, 60.0);
        assert!((playing - Blend::CHANGE).abs() < 0.1, "{playing}");
        run(cloudy, Follow::Change, 10.0);
        // The next forecast arrives half way. It waits for its turn.
        run(rain, Follow::Change, 3.0);
        assert_eq!(run(cloudy, Follow::Change, 20.0).0.amounts(), cloudy.amounts());
        // A window closes half way through a change, and it still ends on time.
        run(rain, Follow::Change, 2.0);
        assert_eq!(run(rain, Follow::Slowly, 4.0).0.amounts(), rain.amounts());
        // The last drops do not stay in the air.
        let drops = Conditions { rain: 0.03, cloud_low: 0.9, ..cloudy };
        run(drops, Follow::Change, 8.0);
        assert_eq!(run(Conditions { rain: 0.0, ..drops }, Follow::Change, 8.0).0.rain, 0.0);
    }

    #[test]
    fn a_change_to_a_storm_has_one_strike_that_ends_with_it() {
        const STRIKE_TAKES: f32 = 1.05; // wx_flicker() in shaders/precipitation.hlsl
        let storm = Conditions { cloud_low: 1.0, rain: 0.8, thunder: 0.8, ..Default::default() };
        let mut blend = Blend::default();
        blend.step(Conditions::default(), Follow::Briefly, 0.0, 0.0);
        let (mut strikes, mut before) = (0, -1.0);
        for frame in 0..600 {
            blend.step(storm, Follow::Briefly, 1.0 / 30.0, 1.0 / 30.0);
            let (by_clock, struck) = blend.strikes();
            if before < 0.0 && struck >= 0.0 {
                strikes += 1;
                assert!(blend.shown.unwrap().thunder > 0.6, "in a dark sky");
            }
            assert!(frame < 31 || by_clock == 0.0, "no other strikes");
            assert!(blend.playing() || struck > STRIKE_TAKES || frame == 0, "over in time: {struck}");
            before = struck;
        }
        assert_eq!(strikes, 1);
        // Back to normal when the desktop is clear.
        for _ in 0..40 {
            blend.step(storm, Follow::Slowly, 1.0 / 30.0, 1.0 / 30.0);
        }
        assert_eq!(blend.strikes(), (1.0, -1.0));
    }

    #[test]
    fn rain_stops_completely() {
        let mut blend = Blend::default();
        blend.step(Conditions { rain: 1.0, snow: 1.0, thunder: 1.0, sleet: 1.0, hail: 1.0, ..Default::default() }, Follow::Slowly, 0.0, 0.0);
        let mut before = 1.0;
        for _ in 0..10 * 60 * 30 {
            let now = blend.step(Conditions::default(), Follow::Slowly, 1.0 / 30.0, 1.0 / 30.0).rain;
            assert!(before - now < 0.001, "no sudden end");
            before = now;
        }
        let dry = blend.step(Conditions::default(), Follow::Slowly, 1.0 / 30.0, 1.0 / 30.0);
        assert_eq!((dry.rain, dry.snow, dry.thunder, dry.sleet, dry.hail), (0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!(crate::precipitation::particles(&dry, [16.0 / 9.0, 1.0]), 0);
    }
}
