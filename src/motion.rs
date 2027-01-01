//! How fast each monitor's sky moves: it eases to a stop and back into motion instead of
//! cutting. A monitor that stood still while the others moved catches up with them unnoticed,
//! or after a longer time fades from its old picture to where they are. Plain arithmetic, no Windows. Owner: stage 5.
//!
//! All monitors follow one clock, the leader. Each remembers how many seconds it is behind.

use std::time::Duration;

/// How long a sky takes to get up to speed, and to come to rest where people can see it.
const START: f32 = 2.5;
const STOP: f32 = 1.5;
/// How much faster than the others a monitor moves while it catches up, at most. Rain or
/// clouds this much faster on one monitor are hard to tell apart from the rest.
const HURRY: f32 = 0.2;
/// Further behind than this, a monitor does not catch up but fades over to where the others
/// are. The same after a picture has stood for so long that the light or weather may differ.
const FAR: f32 = 3.0;
const OLD: Duration = Duration::from_secs(5);
/// How long that fade takes.
const FADE: f32 = 2.0;
/// Less than this many seconds behind is the same picture.
const LEVEL: f32 = 0.001;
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

/// One monitor's share in the movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    aim: Aim,
    /// How far it has got from standing still, 0, to full speed, 1.
    way: f32,
    /// Seconds behind the leader.
    behind: f32,
}

impl Default for Motion {
    /// Already moving, as at the start of the app.
    fn default() -> Motion {
        Motion { aim: Aim::Move, way: 1.0, behind: 0.0 }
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

    pub fn behind(&self) -> f32 {
        self.behind
    }

    /// Whether the picture it stood still on is too far from the present one to carry on from.
    /// `stood` is how long that was.
    pub fn stale(&self, stood: Duration) -> bool {
        self.behind > FAR || stood > OLD
    }

    /// Joins the others at once, which has to be hidden by a fade.
    pub fn level(&mut self) {
        self.behind = 0.0;
    }

    /// For the new window of a monitor when the windows are made anew.
    pub fn beside(others: impl Iterator<Item = Motion>) -> Motion {
        let fastest = others.max_by(|a, b| a.way.total_cmp(&b.way));
        fastest.map_or(Motion::default(), |m| Motion { behind: 0.0, ..m })
    }

    fn step(&mut self, seconds: f32) {
        let change = match self.aim {
            Aim::Move => seconds / START,
            Aim::Rest => -seconds / STOP,
            Aim::Freeze => -1.0,
        };
        self.way = (self.way + change).clamp(0.0, 1.0);
    }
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

/// Moves all monitors on together and returns how many seconds the leader moved.
pub fn advance(motions: &mut [&mut Motion], seconds: f32) -> f32 {
    for motion in motions.iter_mut() {
        motion.step(seconds);
    }
    // As fast as the fastest: when all start together, none falls behind.
    let leader = motions.iter().map(|m| m.speed()).fold(0.0, f32::max) * seconds;
    for motion in motions.iter_mut() {
        let own = motion.speed() * (1.0 + HURRY * motion.behind.min(1.0)) * seconds;
        motion.behind = (motion.behind + leader - own).max(0.0);
        if motion.behind < LEVEL && motion.way == 1.0 {
            motion.behind = 0.0;
        }
    }
    leader
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 30.0;

    /// Two monitors and where each one's picture is, in seconds.
    struct Two {
        motions: [Motion; 2],
        leader: f64,
    }

    impl Two {
        fn new() -> Two {
            Two { motions: [Motion::default(); 2], leader: 0.0 }
        }

        fn at(&self, i: usize) -> f64 {
            self.leader - self.motions[i].behind() as f64
        }

        /// Runs for some seconds and checks every frame of every monitor: never backwards,
        /// never faster than allowed, and no sudden change of speed unless `cut`.
        fn run(&mut self, seconds: f32, cut: bool) {
            let mut before: Option<[f64; 2]> = None;
            for _ in 0..(seconds / FRAME) as usize {
                let was = [self.at(0), self.at(1)];
                let [a, b] = &mut self.motions;
                self.leader += advance(&mut [a, b], FRAME) as f64;
                let speed = [0, 1].map(|i| (self.at(i) - was[i]) / FRAME as f64);
                for i in 0..2 {
                    assert!((-1e-3..=1.0 + HURRY as f64 + 1e-3).contains(&speed[i]), "speed {}", speed[i]);
                    if let (Some(before), false) = (before, cut) {
                        let change = (speed[i] - before[i]).abs();
                        assert!(change < 0.045, "sudden change of speed: {change}");
                    }
                }
                before = Some(speed);
            }
        }
    }

    #[test]
    fn an_uncovered_monitor_starts_gently_where_it_stopped_and_catches_up() {
        let mut two = Two::new();
        two.run(1.0, false);
        let stopped = two.at(1);
        two.motions[1].aim(Aim::Freeze);
        two.run(5.0, false);
        assert!((two.at(0) - 6.0).abs() < 0.1, "the other keeps its pace");
        assert!((two.at(1) - stopped).abs() < 1e-3);

        two.motions[1].aim(Aim::Move);
        two.run(0.2, false);
        assert!(two.at(1) - stopped < 0.02, "no jump at the start");
        two.run(90.0, false);
        assert_eq!(two.motions[1].behind(), 0.0, "in step again");
    }

    #[test]
    fn a_monitor_hidden_for_long_fades_over_instead() {
        let mut two = Two::new();
        two.motions[1].aim(Aim::Freeze);
        two.run(2.0, false);
        assert!(!two.motions[1].stale(Duration::from_secs(2)));
        assert!(two.motions[1].stale(Duration::from_secs(60)), "the light has changed");
        two.run(2.0, false);
        assert!(two.motions[1].stale(Duration::from_secs(4)));
        // Starts from the old picture alone and ends without it, with no sudden step.
        assert_eq!((left(0.0), left(FADE), left(99.0)), (1.0, 0.0, 0.0));
        let steps = (0..60).map(|i| left(i as f32 * FRAME) - left((i + 1) as f32 * FRAME));
        assert!(steps.into_iter().all(|step| (0.0..0.03).contains(&step)));
    }

    #[test]
    fn all_stop_and_start_together() {
        let mut two = Two::new();
        two.run(1.0, false);
        for aim in [Aim::Rest, Aim::Move, Aim::Rest] {
            two.motions.iter_mut().for_each(|m| m.aim(aim));
            two.run(4.0, false);
            assert_eq!(two.motions.map(|m| m.behind()), [0.0; 2], "one sky stays one");
            assert_eq!(two.motions[0].moving(), aim == Aim::Move);
        }
        let rested = two.leader;
        two.run(60.0, false);
        assert_eq!(two.leader, rested);
    }

    #[test]
    fn changing_its_mind_half_way_does_not_jerk() {
        let mut two = Two::new();
        two.motions[1].aim(Aim::Freeze);
        two.run(3.0, false);
        // Too short for either to finish.
        for _ in 0..20 {
            two.motions.iter_mut().for_each(|m| m.aim(Aim::Move));
            two.run(0.7, false);
            two.motions.iter_mut().for_each(|m| m.aim(Aim::Rest));
            two.run(0.4, false);
        }
        // A window that flickers over one of them.
        for _ in 0..20 {
            two.motions.iter_mut().for_each(|m| m.aim(Aim::Move));
            two.run(0.5, false);
            two.motions[0].aim(Aim::Freeze);
            two.run(0.3, true);
        }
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
