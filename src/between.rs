//! Clouds that move on every frame without being drawn on every frame. They are drawn for a few
//! moments a second, and the frames in between are made from the moment before and the one after, by
//! moving each cloud to where it is by then. So what is shown is always a little behind: the later
//! moment has to be finished before it is needed. It is drawn in strips, a part in each frame, to
//! keep all frames equally quick. Only the timing, without any Windows; render.rs draws, and
//! shaders/compose.hlsl puts the two together. Owner: the skeleton.

use crate::state::drifted;

/// Seconds of movement from one moment to the next. The nearest clouds cross about 4 pixels of a
/// 4K screen in that time. What is shown is twice this behind.
pub const APART: f32 = 0.125;
/// More movement than this since the last frame is no movement but another picture.
const JUMP: f32 = 2.0 * APART;

/// Which clouds to draw: `Scene::time` and `Scene::drift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub time: f32,
    pub drift: [f32; 2],
}

impl Moment {
    pub fn earlier(&self, seconds: f32, wind: [f32; 2]) -> Moment {
        Moment {
            time: (self.time - seconds).rem_euclid(3600.0),
            drift: drifted(self.drift.map(f64::from), wind, -seconds).map(|d| d as f32),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moved {
    /// The sky stands still.
    Not,
    On,
    /// Everything has to be drawn anew.
    Elsewhere,
}

pub struct Between {
    pub from: Moment,
    pub to: Moment,
    /// Being drawn, for when `to` is reached.
    pub next: Moment,
    /// 0 at `from`, 1 at `to`. Also how much of `next` must be finished.
    pub way: f32,
    now: f32,
}

impl Between {
    pub fn new(now: Moment, wind: [f32; 2]) -> Between {
        let before = |moments: f32| now.earlier(moments * APART, wind);
        Between { from: before(2.0), to: before(1.0), next: now, way: 0.0, now: now.time }
    }

    /// Goes on to `now`. After that, call `turn` until it is false.
    pub fn go_on(&mut self, now: Moment) -> Moved {
        // The clock starts again after an hour.
        let moved = (now.time - self.now + 1800.0).rem_euclid(3600.0) - 1800.0;
        if !(-0.05..=JUMP).contains(&moved) {
            return Moved::Elsewhere;
        }
        if moved <= 0.0 {
            return Moved::Not;
        }
        self.now = now.time;
        self.way += moved / APART;
        Moved::On
    }

    /// True when `next` is needed now. It has become `to`, and there is a new one to begin.
    pub fn turn(&mut self, now: Moment, wind: [f32; 2]) -> bool {
        if self.way < 1.0 {
            return false;
        }
        self.way -= 1.0;
        (self.from, self.to) = (self.to, self.next);
        self.next = now.earlier(self.way * APART, wind);
        true
    }

    /// How far the clouds shown have drifted since `from`, and since `to`, which is ahead of them.
    pub fn drift_since(&self) -> [f32; 2] {
        // `drift` starts again at 100.
        let apart = (self.to.drift[0] - self.from.drift[0] + 50.0).rem_euclid(100.0) - 50.0;
        [apart * self.way, apart * (self.way - 1.0)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIND: [f32; 2] = [0.0033, 0.0005];

    /// Shows `frames` frames and returns where the clouds were in each.
    fn run(between: &mut Between, start: Moment, frame: f32, frames: usize) -> (Moment, Vec<f32>) {
        let (mut now, mut shown) = (start, Vec::new());
        for i in 1..=frames {
            now = start.earlier(-frame * i as f32, WIND);
            assert_ne!(between.go_on(now), Moved::Elsewhere);
            while between.turn(now, WIND) {}
            let [since, until] = between.drift_since();
            let (a, b) = (between.from.drift[0] + since, between.to.drift[0] + until);
            let apart = (a - b + 50.0).rem_euclid(100.0) - 50.0;
            assert!(apart.abs() < 2e-5, "both pictures show the clouds in the same place: {a} {b}");
            shown.push((now.drift[0] - a + 50.0).rem_euclid(100.0) - 50.0);
        }
        (now, shown)
    }

    #[test]
    fn clouds_follow_evenly_at_any_refresh_rate() {
        for rate in [24.0, 59.94, 60.0, 144.0, 360.0] {
            for start in [5.0, 99.9999] {
                let now = Moment { time: 3599.5, drift: [start, 1.0] };
                let mut between = Between::new(now, WIND);
                let (_, behind) = run(&mut between, now, 1.0 / rate, rate as usize * 2);
                for behind in behind {
                    assert!((behind / WIND[0] - 2.0 * APART).abs() < 0.008, "{rate}: {}", behind / WIND[0]);
                }
            }
        }
    }

    #[test]
    fn standing_still_changes_nothing() {
        let now = Moment { time: 10.0, drift: [5.0, 1.0] };
        let mut between = Between::new(now, WIND);
        let (now, _) = run(&mut between, now, 1.0 / 60.0, 20);
        let before = between.drift_since();
        assert_eq!(between.go_on(now), Moved::Not);
        assert!(!between.turn(now, WIND));
        assert_eq!(between.drift_since(), before);
    }

    #[test]
    fn a_jump_starts_over() {
        let now = Moment { time: 10.0, drift: [5.0, 1.0] };
        for to in [10.5, 9.5, 2000.0] {
            let mut between = Between::new(now, WIND);
            assert_eq!(between.go_on(Moment { time: to, ..now }), Moved::Elsewhere);
        }
        let mut between = Between::new(Moment { time: 3599.95, ..now }, WIND);
        assert_eq!(between.go_on(Moment { time: 0.05, ..now }), Moved::On);
    }
}
