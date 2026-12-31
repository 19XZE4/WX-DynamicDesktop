//! What to do when the graphics fail: try again, but never in a tight loop, and after
//! several failures leave the graphics card alone and draw in software for a while. A bad
//! driver freezes the whole PC for seconds each time it is reset, so trying for ever would
//! make the PC unusable. Only the decisions, without any Windows. Owner: the skeleton.

use std::time::{Duration, Instant};

const MINUTE: Duration = Duration::from_secs(60);
/// Failures further back than this are forgotten.
const MEMORY: Duration = Duration::from_secs(600);
/// This many failures within `MEMORY` are the graphics card's last...
const ENOUGH: usize = 3;
/// ...for this long.
const SOFTWARE: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub struct Recovery {
    failures: Vec<Instant>,
    changes: Vec<Instant>,
    next: Option<Instant>,
    software_until: Option<Instant>,
}

impl Recovery {
    /// Something in Direct3D failed. Returns how long to leave it alone.
    pub fn failed(&mut self, now: Instant) -> Duration {
        self.failures.retain(|&at| now.duration_since(at) < MEMORY);
        self.failures.push(now);
        if self.failures.len() >= ENOUGH && !self.software(now) {
            self.software_until = Some(now + SOFTWARE);
        }
        self.wait(now, self.failures.len())
    }

    /// Graphics cards or drivers came or went, so the card deserves another chance. The
    /// first few times at once, but not over and over, should Windows never settle.
    pub fn changed(&mut self, now: Instant) {
        self.software_until = None;
        self.changes.retain(|&at| now.duration_since(at) < MEMORY);
        self.changes.push(now);
        if self.changes.len() > ENOUGH {
            self.wait(now, self.changes.len());
        }
    }

    fn wait(&mut self, now: Instant, times: usize) -> Duration {
        let wait = (Duration::from_secs(1) * 2u32.pow((times - 1).min(8) as u32)).min(2 * MINUTE);
        self.next = Some(now + wait);
        wait
    }

    /// The person is waiting for the picture, so do not wait any longer with the next try.
    pub fn hurry(&mut self) {
        self.next = None;
    }

    /// Whether it is time for another try.
    pub fn ready(&self, now: Instant) -> bool {
        self.next.is_none_or(|next| now >= next)
    }

    /// Whether to draw without the graphics card.
    pub fn software(&self, now: Instant) -> bool {
        self.software_until.is_some_and(|until| now < until)
    }

    /// True once, when it is time to try the graphics card again.
    pub fn software_over(&mut self, now: Instant) -> bool {
        self.software_until.take_if(|until| now >= *until).is_some()
    }

    /// The app itself was brought down by the graphics on its last starts.
    pub fn distrust(&mut self, now: Instant) {
        self.software_until = Some(now + SOFTWARE);
    }
}

/// How many starts in a row may end before the graphics have proved themselves. A driver
/// can take the whole app down with it, and then only the next start can do better.
const BAD_STARTS: u32 = 3;

/// From what the last start left behind: whether to avoid the graphics card this time, and
/// what to leave for the next start until this one has proved itself.
pub fn starting(left: Option<&str>) -> (bool, String) {
    let bad = left.and_then(|text| text.trim().parse::<u32>().ok()).unwrap_or(0);
    let avoid = bad >= BAD_STARTS;
    // After a start without the card, the next one may try it again.
    (avoid, if avoid { 1 } else { bad + 1 }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_failure_is_soon_forgiven() {
        let start = Instant::now();
        let mut recovery = Recovery::default();
        assert!(recovery.ready(start));
        assert_eq!(recovery.failed(start), Duration::from_secs(1));
        assert!(!recovery.ready(start));
        assert!(recovery.ready(start + Duration::from_secs(1)));
        assert!(!recovery.software(start));
        // A driver update every day never adds up.
        for day in 1..10 {
            let now = start + day * 1440 * MINUTE;
            assert_eq!(recovery.failed(now), Duration::from_secs(1));
            assert!(!recovery.software(now));
        }
    }

    #[test]
    fn a_failing_card_is_left_alone_for_an_hour() {
        let mut now = Instant::now();
        let mut recovery = Recovery::default();
        for _ in 0..3 {
            now += recovery.failed(now);
        }
        assert!(recovery.software(now));
        assert!(!recovery.software_over(now));
        now += 61 * MINUTE;
        assert!(recovery.software_over(now));
        assert!(!recovery.software_over(now));
        assert!(!recovery.software(now));
    }

    #[test]
    fn a_new_driver_gets_a_chance_but_not_endless_ones() {
        let mut now = Instant::now();
        let mut recovery = Recovery::default();
        for _ in 0..3 {
            now += recovery.failed(now);
        }
        recovery.changed(now);
        assert!(recovery.ready(now) && !recovery.software(now));
        recovery.failed(now);
        assert!(recovery.software(now));
        now += 60 * MINUTE;
        let mut changes = 0;
        for second in 0..3600 {
            let now = now + Duration::from_secs(second);
            if recovery.ready(now) {
                recovery.changed(now);
                changes += 1;
            }
        }
        assert!(changes < 60, "{changes} changes in an hour");
    }

    #[test]
    fn endless_failures_are_tried_ever_less_often() {
        let start = Instant::now();
        let (mut now, mut tries) = (start, 0);
        let mut recovery = Recovery::default();
        while now < start + 60 * MINUTE {
            now += recovery.failed(now);
            tries += 1;
        }
        assert!(tries < 60, "{tries} tries in an hour");
    }

    #[test]
    fn a_driver_that_crashes_the_app_is_avoided_on_the_fourth_start() {
        let mut left = None;
        let mut avoided = Vec::new();
        for _ in 0..5 {
            let (avoid, next) = starting(left.as_deref());
            avoided.push(avoid);
            left = Some(next);
        }
        assert_eq!(avoided, [false, false, false, true, false]);
        assert_eq!(starting(Some("nonsense")), (false, "1".into()));
    }
}
