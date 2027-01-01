//! How fast the sky moves: it eases to a stop and back into motion instead of cutting. There is
//! one clock for all monitors, so they can never get out of step. Plain arithmetic, no Windows.
//! Owner: stage 5.

use std::time::Duration;

/// How long the sky takes to get up to speed, and to come to rest.
const START: f32 = 2.5;
const STOP: f32 = 2.5;
/// A picture that stood for longer may differ from the next one in its light, so it fades over...
const OLD: Duration = Duration::from_secs(5);
/// ...for this many seconds.
const FADE: f32 = 2.0;
/// How much longer than planned a frame may take before the sky waits for it. Whatever held
/// the app up, from a busy moment to a night's sleep, must not make the picture jump.
const LATE: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    Move,
    /// Come to rest gently, in plain view.
    Rest,
    /// Nobody sees it: stand still at once.
    Freeze,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    aim: Aim,
    /// How far it has got from standing still, 0, to full speed, 1.
    way: f32,
}

impl Default for Motion {
    /// Already moving, as at the start of the app.
    fn default() -> Motion {
        Motion { aim: Aim::Move, way: 1.0 }
    }
}

impl Motion {
    /// What it does from the next step on. The time until then still counts as before.
    pub fn aim(&mut self, aim: Aim) {
        self.aim = aim;
        if aim == Aim::Freeze {
            self.way = 0.0;
        }
    }

    pub fn moving(&self) -> bool {
        self.aim == Aim::Move || self.way > 0.0
    }

    /// 0 when it stands still, 1 at full speed.
    pub fn speed(&self) -> f32 {
        self.way * self.way * (3.0 - 2.0 * self.way)
    }

    /// Goes on for some seconds and returns how many seconds the sky moved in them.
    pub fn advance(&mut self, seconds: f32) -> f32 {
        let change = match self.aim {
            Aim::Move => seconds / START,
            Aim::Rest => -seconds / STOP,
            Aim::Freeze => -1.0,
        };
        self.way = (self.way + change).clamp(0.0, 1.0);
        self.speed() * seconds
    }
}

/// Whether a picture that stood for this long should fade into the next.
pub fn stale(stood: Duration) -> bool {
    stood > OLD
}

/// How much of an old picture is left, 1 to 0, once it has been fading for some seconds.
pub fn left(seconds: f32) -> f32 {
    let way = (seconds / FADE).clamp(0.0, 1.0);
    1.0 - way * way * (3.0 - 2.0 * way)
}

/// The part of the time since the last frame that counts as movement. `planned` is how long
/// that frame was meant to stay up.
pub fn counted(passed: Duration, planned: Duration) -> f32 {
    passed.as_secs_f32().min(planned.as_secs_f32() + LATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 30.0;

    /// Runs for some seconds and returns how far the sky moved. Checks every frame: never
    /// backwards, never faster than normal, and no sudden change of speed.
    fn run(motion: &mut Motion, seconds: f32) -> f32 {
        let (mut moved, mut before) = (0.0, motion.speed());
        for _ in 0..(seconds / FRAME).round() as usize {
            let step = motion.advance(FRAME);
            let speed = step / FRAME;
            assert!((0.0..=1.001).contains(&speed), "speed {speed}");
            assert!((speed - before).abs() < 0.03, "sudden change of speed: {before} to {speed}");
            (moved, before) = (moved + step, speed);
        }
        moved
    }

    #[test]
    fn stops_and_starts_gently() {
        let mut motion = Motion::default();
        assert!((run(&mut motion, 2.0) - 2.0).abs() < 0.01);
        for _ in 0..3 {
            motion.aim(Aim::Rest);
            assert!(run(&mut motion, STOP + 0.1) > 0.5, "slows down instead of cutting");
            assert!(!motion.moving());
            assert_eq!(run(&mut motion, 60.0), 0.0, "and stays there");
            motion.aim(Aim::Move);
            assert!(motion.moving());
            run(&mut motion, START + 0.1);
            assert_eq!(motion.speed(), 1.0);
        }
    }

    #[test]
    fn changing_its_mind_half_way_does_not_jerk() {
        let mut motion = Motion::default();
        // Too short for either to finish.
        for i in 0..40 {
            motion.aim(if i % 2 == 0 { Aim::Rest } else { Aim::Move });
            run(&mut motion, [0.7, 0.4, 1.3][i % 3]);
        }
    }

    #[test]
    fn an_old_picture_fades_without_a_step() {
        assert!(!stale(Duration::from_secs(2)) && stale(Duration::from_secs(60)));
        assert_eq!((left(0.0), left(FADE), left(99.0)), (1.0, 0.0, 0.0));
        let steps = (0..60).map(|i| left(i as f32 * FRAME) - left((i + 1) as f32 * FRAME));
        assert!(steps.into_iter().all(|step| (0.0..0.03).contains(&step)));
    }

    #[test]
    fn a_late_frame_does_not_make_the_sky_jump() {
        let ms = Duration::from_millis;
        assert!((counted(ms(33), ms(33)) - 0.033).abs() < 1e-6);
        assert!(counted(ms(1500), ms(33)) < 0.1);
        assert!(counted(Duration::from_secs(8 * 3600), ms(83)) < 0.15, "after a night's sleep");
        assert!((counted(ms(1000), ms(1000)) - 1.0).abs() < 1e-6, "a calm sky is drawn that seldom");
    }
}
