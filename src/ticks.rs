//! How often a monitor's signal really comes. Windows may put all monitors together at the pace
//! of the fastest: then a 60 Hz monitor beside one of 120 Hz asks for 120 frames a second, half of
//! which nobody sees. So this counts, and says for how many signals a frame should stay. Going by
//! the signals rather than the clock keeps the movement even. Plain arithmetic, no Windows.
//! Owner: the skeleton.

use std::time::{Duration, Instant};

/// Frames to count before believing it.
const COUNTED: u32 = 24;
/// A longer wait than this was no signal, but a pause in drawing.
const PAUSE: Duration = Duration::from_millis(150);
/// The most signals that Direct3D can keep a frame for.
pub const MOST: u32 = 4;

#[derive(Clone, Copy, Debug)]
pub struct Ticks {
    /// Time from one signal to the next. At first as the monitor should be.
    apart: Duration,
    last: Option<Instant>,
    /// Time and number of signals counted since `apart` was worked out.
    sum: (Duration, u32),
    frames: u32,
}

impl Ticks {
    pub fn new(refresh: Duration) -> Ticks {
        Ticks { apart: refresh, last: None, sum: Default::default(), frames: 0 }
    }

    /// For how many signals a frame should stay, to be there for `wait`.
    pub fn in_time(&self, wait: Duration) -> u32 {
        // Rather a frame too many than an uneven movement.
        ((wait.as_secs_f32() / self.apart.as_secs_f32() + 0.45) as u32).clamp(1, MOST)
    }

    /// A frame was handed over at the signal, after one that stayed for `signals`.
    pub fn handed(&mut self, now: Instant, signals: u32) {
        let passed = self.last.replace(now).map(|last| now.saturating_duration_since(last));
        let Some(passed) = passed.filter(|p| *p < PAUSE) else {
            (self.sum, self.frames) = Default::default();
            return;
        };
        self.sum = (self.sum.0 + passed, self.sum.1 + signals);
        self.frames += 1;
        if self.frames == COUNTED {
            self.apart = (self.sum.0 / self.sum.1).max(Duration::from_micros(500));
            (self.sum, self.frames) = Default::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn hertz(rate: u32) -> Duration {
        Duration::from_nanos(1_000_000_000 / rate as u64)
    }

    /// Draws for two seconds on signals at this rate, and returns the frames in the second one.
    fn frames(monitor: u32, signals: u32, wait: Duration) -> u32 {
        let (mut ticks, mut now, mut frames) = (Ticks::new(hertz(monitor)), Instant::now(), 0);
        let (half, end) = (now + Duration::from_secs(1), now + Duration::from_secs(2));
        while now < end {
            let stays = ticks.in_time(wait);
            now += hertz(signals) * stays;
            ticks.handed(now, stays);
            frames += (now >= half) as u32;
        }
        frames
    }

    #[test]
    fn a_slow_monitor_beside_a_fast_one_keeps_its_own_pace() {
        assert!(frames(60, 120, hertz(60)).abs_diff(60) <= 1);
        assert!(frames(60, 240, hertz(60)).abs_diff(60) <= 1);
        assert!(frames(60, 144, hertz(60)).abs_diff(72) <= 1);
    }

    #[test]
    fn a_monitor_with_signals_of_its_own_gets_every_frame() {
        for rate in [60, 75, 120, 144, 240] {
            assert!(frames(rate, rate, hertz(rate)).abs_diff(rate) <= 1, "{rate}");
        }
        assert!(frames(120, 120, hertz(60)).abs_diff(60) <= 1, "calm clouds");
    }

    #[test]
    fn a_pause_is_not_counted_and_late_frames_do_no_harm() {
        let mut ticks = Ticks::new(hertz(60));
        let mut now = Instant::now();
        for i in 0..200 {
            now += if i % 10 == 9 { Duration::from_secs(1) } else { hertz(60) };
            ticks.handed(now, 1);
        }
        assert_eq!(ticks.in_time(hertz(60)), 1);
        // Too busy for more than half the signals: no reason to skip any.
        for _ in 0..50 {
            now += hertz(60) * 2;
            ticks.handed(now, 1);
        }
        assert_eq!(ticks.in_time(hertz(60)), 1);
        for _ in 0..50 {
            now += hertz(60);
            ticks.handed(now, 1);
        }
        assert_eq!(ticks.in_time(hertz(60)), 1);
    }
}
