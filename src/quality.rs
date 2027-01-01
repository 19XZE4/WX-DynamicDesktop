//! Keeps slow graphics within their share: when drawing takes too much of the graphics
//! card's time, the picture gets softer one step at a time, and sharper again when there is
//! room. Never touches colours or movement, and frame rate only when the softest picture is
//! still far too much, as on a PC without a graphics card. Only the decision, without any
//! Windows; the steps are carried out by render.rs. Owner: the skeleton.

use std::time::Duration;

/// How finely things are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// The picture's size, as a share of the monitor's. Windows enlarges it to fit.
    pub picture: f32,
    /// The clouds are this many times smaller than the picture, each way.
    pub clouds: u32,
    /// At how many points each pixel of the clouds is worked out: 4 supersamples them.
    pub points: u32,
    /// A new frame for this many refreshes of the monitor.
    pub refreshes: u32,
}

/// From the full look down. First the clouds, being soft already, then every other frame; the
/// sharp things in the picture (stars, the moon's edge, rain) only when that is not enough.
pub const STEPS: [Quality; 6] = [
    Quality { picture: 1.0, clouds: 1, points: 4, refreshes: 1 },
    Quality { picture: 1.0, clouds: 1, points: 1, refreshes: 1 },
    Quality { picture: 1.0, clouds: 2, points: 1, refreshes: 1 },
    Quality { picture: 1.0, clouds: 2, points: 1, refreshes: 2 },
    Quality { picture: 0.75, clouds: 2, points: 1, refreshes: 2 },
    Quality { picture: 0.5, clouds: 2, points: 1, refreshes: 2 },
];

impl Quality {
    pub fn picture_size(&self, monitor: (u32, u32)) -> (u32, u32) {
        let scaled = |pixels: u32| ((pixels as f32 * self.picture).round() as u32).max(1);
        (scaled(monitor.0), scaled(monitor.1))
    }

    /// Points worked out per monitor pixel over the same time, for the picture and for the clouds.
    fn work(&self) -> (f32, f32) {
        let picture = self.picture * self.picture;
        let clouds = (self.clouds * self.clouds) as f32;
        (picture / self.refreshes as f32, picture / clouds * self.points as f32)
    }
}

/// The most that going from step `from` to the sharper step `to` can multiply the cost by.
fn dearer(from: usize, to: usize) -> f32 {
    let (now, then) = (STEPS[from].work(), STEPS[to].work());
    (then.0 / now.0).max(then.1 / now.1)
}

/// The share of the graphics card's time that drawing may take, 0 to 1. Graphics that are
/// part of the processor are slow and share its power, so they get much less. A
/// card of its own shows the full look unless it really struggles.
pub fn budget(integrated: bool) -> f32 {
    if integrated { 0.08 } else { 0.20 }
}

pub struct Governor {
    budget: f32,
    step: usize,
    /// No sharper than this, because there was no memory for it.
    sharpest: usize,
    /// How many times longer than usual each frame stays up.
    slower: u32,
    over: u32,
    under: u32,
}

impl Governor {
    /// How often to call `judge`.
    pub const EVERY: Duration = Duration::from_secs(10);
    /// Fewer frames than this say too little, unless they were too dear.
    const FRAMES: u32 = 5;
    /// This many verdicts in a row before getting softer, or sharper.
    const SOFTER: u32 = 2;
    const SHARPER: u32 = 6;

    /// The most that frames are stretched: 15 a second become about two.
    const SLOWEST: u32 = 8;

    pub fn new(budget: f32, step: usize, sharpest: usize) -> Governor {
        let last = STEPS.len() - 1;
        let sharpest = sharpest.min(last);
        Governor { budget, step: step.clamp(sharpest, last), sharpest, slower: 1, over: 0, under: 0 }
    }

    pub fn slower(&self) -> u32 {
        self.slower
    }

    pub fn step(&self) -> usize {
        self.step
    }

    /// `busy` is how long the graphics card drew for over the last `passed`, in `frames`
    /// frames. True when `step` or `slower` changed.
    pub fn judge(&mut self, busy: Duration, frames: u32, passed: Duration) -> bool {
        let share = if passed.is_zero() { 0.0 } else { busy.as_secs_f32() / passed.as_secs_f32() };
        if frames == 0 || (frames < Self::FRAMES && share <= self.budget) {
            // Paused, covered or barely drawing. No reason to change anything.
            (self.over, self.under) = (0, 0);
            return false;
        }
        let before = (self.step, self.slower);
        let room = if self.slower > 1 {
            share * 2.0 < self.budget
        } else {
            self.step > self.sharpest && share * dearer(self.step, self.step - 1) < self.budget
        };
        self.over = if share > self.budget { self.over + 1 } else { 0 };
        self.under = if room { self.under + 1 } else { 0 };
        if self.over >= Self::SOFTER && self.step + 1 < STEPS.len() {
            // Far over: one step would not do.
            let steps = if share > 2.0 * self.budget { 2 } else { 1 };
            self.step = (self.step + steps).min(STEPS.len() - 1);
        } else if self.over >= Self::SOFTER && share > 1.5 * self.budget && self.slower < Self::SLOWEST {
            self.slower *= 2;
        } else if self.under >= Self::SHARPER {
            if self.slower > 1 {
                self.slower /= 2;
            } else {
                self.step -= 1;
            }
        }
        if (self.step, self.slower) == before {
            return false;
        }
        (self.over, self.under) = (0, 0);
        true
    }
}

/// The step to start with is remembered, so that a slow PC does not start over every time.
/// Only for the same graphics.
pub fn remembered(text: &str, adapter: &str) -> usize {
    text.split_once(' ')
        .filter(|(_, name)| name.trim_end() == adapter)
        .and_then(|(step, _)| step.parse().ok())
        .filter(|&step| step < STEPS.len())
        .unwrap_or(0)
}

pub fn to_remember(step: usize, adapter: &str) -> String {
    format!("{step} {adapter}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEN: Duration = Duration::from_secs(10);
    /// The clouds' work with the full look.
    const FULL: f32 = 4.0;

    /// Runs for ten minutes on graphics that spend these shares of their time on the picture and on
    /// the clouds with the full look. Returns every step taken.
    fn run(governor: &mut Governor, picture: f32, clouds: f32) -> Vec<usize> {
        (0..60)
            .filter_map(|_| {
                let (p, c) = STEPS[governor.step()].work();
                let share = (picture * p + clouds * c / FULL) / governor.slower() as f32;
                let frames = 600 / STEPS[governor.step()].refreshes / governor.slower();
                let busy = TEN.mul_f32(share.min(1.0));
                governor.judge(busy, frames, TEN).then(|| governor.step())
            })
            .collect()
    }

    #[test]
    fn capable_graphics_keep_the_full_look() {
        let mut governor = Governor::new(budget(false), 0, 0);
        assert!(run(&mut governor, 0.05, 0.12).is_empty());
    }

    #[test]
    fn slow_graphics_settle_within_the_target_and_stay_there() {
        for slower in [1.0, 2.0, 4.0, 6.0, 8.0, 12.0] {
            let mut governor = Governor::new(budget(true), 0, 0);
            let (picture, clouds) = (0.04 * slower, 0.12 * slower);
            let steps = run(&mut governor, picture, clouds);
            assert!(steps.len() <= 3, "{slower}: {steps:?}");
            assert!(steps.is_sorted(), "{slower} went back and forth: {steps:?}");
            let (p, c) = STEPS[governor.step()].work();
            let share = (picture * p + clouds * c / FULL) / governor.slower() as f32;
            assert!(share <= 1.5 * 0.08, "{slower}: step {} takes {share}", governor.step());
        }
    }

    #[test]
    fn sharpens_again_when_the_weather_clears() {
        let mut governor = Governor::new(budget(true), 0, 0);
        run(&mut governor, 0.05, 0.4);
        assert!(governor.step() > 0);
        run(&mut governor, 0.015, 0.0);
        assert_eq!(governor.step(), 0);
    }

    #[test]
    fn without_a_graphics_card_frames_slow_down_and_recover() {
        let mut governor = Governor::new(budget(true), 4, 0);
        run(&mut governor, 8.0, 8.0);
        assert_eq!((governor.step(), governor.slower()), (STEPS.len() - 1, 8));
        run(&mut governor, 0.001, 0.001);
        assert_eq!((governor.step(), governor.slower()), (0, 1));
    }

    #[test]
    fn never_sharper_than_memory_allows() {
        let mut governor = Governor::new(budget(false), 0, 2);
        assert_eq!(governor.step(), 2);
        assert!(run(&mut governor, 0.001, 0.001).is_empty());
    }

    #[test]
    fn seconds_for_each_frame_get_the_softest_picture() {
        let mut governor = Governor::new(budget(true), 0, 0);
        for _ in 0..20 {
            governor.judge(Duration::from_secs(9), 3, TEN);
        }
        assert_eq!((governor.step(), governor.slower()), (STEPS.len() - 1, 8));
        // A few cheap frames, as when a window covers the sky, say nothing.
        assert!((0..20).all(|_| !governor.judge(Duration::from_millis(1), 3, TEN)));
    }

    #[test]
    fn a_covered_sky_that_draws_now_and_then_changes_nothing() {
        let mut governor = Governor::new(budget(true), 0, 0);
        for i in 0..60 {
            let frames = (i % 6 == 0) as u32;
            assert!(!governor.judge(Duration::from_secs(frames as u64), frames, TEN));
        }
    }

    #[test]
    fn a_pause_changes_nothing() {
        let mut governor = Governor::new(budget(true), 3, 0);
        for _ in 0..100 {
            assert!(!governor.judge(Duration::ZERO, 0, TEN));
        }
    }

    #[test]
    fn remembers_the_step_for_the_same_graphics() {
        let text = to_remember(3, "Intel(R) UHD Graphics 630");
        assert_eq!(remembered(&text, "Intel(R) UHD Graphics 630"), 3);
        assert_eq!(remembered(&text, "NVIDIA GeForce RTX 2070"), 0);
        assert_eq!(remembered("9 x", "x"), 0);
        assert_eq!(remembered("", ""), 0);
    }
}
