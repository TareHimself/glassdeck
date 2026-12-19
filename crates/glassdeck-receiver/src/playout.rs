use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Microseconds on a clock that only moves forward. Pacing can't use the wall clock: the keyboard
/// boots in 1970 and the host then sets it, which would make every frame decades late.
pub fn steady_micros() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// Maps paced presentation times onto `steady_micros`, `delay_us` behind the first picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayoutClock {
    anchor_wall_us: u64,
    anchor_pts_us: u64,
}

impl PlayoutClock {
    pub fn start(first_pts_us: u64, now_us: u64, delay_us: u64) -> Self {
        Self { anchor_wall_us: now_us + delay_us, anchor_pts_us: first_pts_us }
    }

    pub fn due_us(&self, pts_us: u64) -> u64 {
        self.anchor_wall_us + pts_us.saturating_sub(self.anchor_pts_us)
    }
}

/// The longest one picture is waited for. A stream or file picks its own times, and one far ahead would hold its thread for good.
pub const MAX_WAIT_US: u64 = 5_000_000;
const STOP_CHECK_US: u64 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    In(u64),
    TooFarAhead(u64),
    Late(u64),
}

fn due(due_us: u64, now_us: u64) -> Due {
    match due_us.checked_sub(now_us) {
        Some(ahead) if ahead > MAX_WAIT_US => Due::TooFarAhead(ahead),
        Some(ahead) => Due::In(ahead),
        None => Due::Late(now_us - due_us),
    }
}

/// Sleeps until `due_us` on `steady_micros`, or for `MAX_WAIT_US` if that's sooner; returns how late we already were if it had passed.
pub fn wait_until(due_us: u64) -> u64 {
    let never_stopped = AtomicBool::new(false);
    wait_until_or_stopped(due_us, &never_stopped)
}

/// `wait_until`, given up as soon as `stop` is set.
pub fn wait_until_or_stopped(due_us: u64, stop: &AtomicBool) -> u64 {
    let now = steady_micros();
    let wait = match due(due_us, now) {
        Due::In(ahead) => ahead,
        Due::TooFarAhead(ahead) => {
            eprintln!("warning: a picture is due in {:.1} s, and is shown after {:.1} s, the longest one is waited for", ahead as f64 / 1e6, MAX_WAIT_US as f64 / 1e6);
            MAX_WAIT_US
        }
        Due::Late(late) => return late,
    };
    let end = now + wait;
    while !stop.load(Ordering::Relaxed) {
        match end.saturating_sub(steady_micros()) {
            0 => break,
            left => thread::sleep(Duration::from_micros(left.min(STOP_CHECK_US))),
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYOUT_DELAY_US: u64 = 500_000;

    #[test]
    fn first_frame_waits_for_the_playout_delay() {
        let clock = PlayoutClock::start(0, 1_000_000, PLAYOUT_DELAY_US);
        assert_eq!(clock.due_us(0), 1_000_000 + PLAYOUT_DELAY_US);
    }

    #[test]
    fn later_frames_keep_their_spacing() {
        let clock = PlayoutClock::start(500_000, 1_000_000, PLAYOUT_DELAY_US);
        assert_eq!(clock.due_us(533_333) - clock.due_us(500_000), 33_333);
    }

    #[test]
    fn a_picture_due_far_ahead_is_waited_for_no_longer_than_the_longest_wait() {
        assert_eq!(due(1_000 + MAX_WAIT_US, 1_000), Due::In(MAX_WAIT_US));
        assert_eq!(due(1_001 + MAX_WAIT_US, 1_000), Due::TooFarAhead(MAX_WAIT_US + 1));
        assert_eq!(due(u64::MAX, 1_000), Due::TooFarAhead(u64::MAX - 1_000));
        assert_eq!(due(1_500, 1_000), Due::In(500));
        assert_eq!(due(1_000, 1_500), Due::Late(500));
    }

    #[test]
    fn a_stop_ends_the_wait_for_a_picture() {
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(50));
                stop.store(true, Ordering::Relaxed);
            });
            assert_eq!(wait_until_or_stopped(u64::MAX, &stop), 0);
        });
        assert!(started.elapsed() < Duration::from_micros(MAX_WAIT_US / 2), "{:?}", started.elapsed());
    }

    #[test]
    fn frames_before_the_anchor_are_due_at_the_anchor() {
        let clock = PlayoutClock::start(500_000, 0, PLAYOUT_DELAY_US);
        assert_eq!(clock.due_us(400_000), clock.due_us(500_000));
    }
}
