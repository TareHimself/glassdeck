//! When host sides that failed start again. Often it's only that the PC was busy, so a call took too
//! long. One that keeps failing waits longer each time.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use glassdeck_proto::ScriptTarget;

const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// After running this long, a failure counts as the first again.
const RECOVERED: Duration = Duration::from_secs(60);

struct Failures {
    in_a_row: u32,
    now: State,
}

#[derive(Clone, Copy)]
enum State {
    Waiting { due: Instant },
    Running { since: Instant },
}

/// The host sides that have failed, until one isn't wanted any more.
#[derive(Default)]
pub struct Restarts(BTreeMap<ScriptTarget, Failures>);

impl Restarts {
    /// It stopped with an error, or couldn't start.
    pub fn failed(&mut self, target: ScriptTarget, now: Instant) {
        let before = match self.0.get(&target) {
            Some(Failures { now: State::Running { since }, .. }) if now.saturating_duration_since(*since) >= RECOVERED => 0,
            Some(failures) => failures.in_a_row,
            None => 0,
        };
        let in_a_row = before.saturating_add(1);
        self.0.insert(target, Failures { in_a_row, now: State::Waiting { due: now + wait_after(in_a_row) } });
    }

    /// It started, whether or not it was due.
    pub fn started(&mut self, target: ScriptTarget, now: Instant) {
        if let Some(failures) = self.0.get_mut(&target) {
            failures.now = State::Running { since: now };
        }
    }

    /// It isn't wanted any more, or it's a different one now.
    pub fn forget(&mut self, target: ScriptTarget) {
        self.0.remove(&target);
    }

    /// When the next one starts again.
    pub fn next_due(&self) -> Option<Instant> {
        self.0.iter().filter_map(|(_, failures)| failures.due()).min()
    }

    /// Those that start again by `now`.
    pub fn due(&self, now: Instant) -> Vec<ScriptTarget> {
        self.0.iter().filter(|(_, failures)| failures.due().is_some_and(|due| due <= now)).map(|(&target, _)| target).collect()
    }
}

impl Failures {
    fn due(&self) -> Option<Instant> {
        match self.now {
            State::Waiting { due } => Some(due),
            State::Running { .. } => None,
        }
    }
}

fn wait_after(failures_in_a_row: u32) -> Duration {
    let doubled = failures_in_a_row.saturating_sub(1);
    FIRST_WAIT.saturating_mul(2u32.saturating_pow(doubled)).min(LONGEST_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const METER: ScriptTarget = ScriptTarget::Widget(2);

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn one_that_keeps_failing_waits_longer_up_to_a_limit() {
        let mut restarts = Restarts::default();
        let mut now = Instant::now();
        for wait in [1, 2, 4, 8, 16, 32, 60, 60] {
            restarts.failed(METER, now);
            assert_eq!(restarts.next_due(), Some(now + seconds(wait)));
            assert!(restarts.due(now + seconds(wait) - Duration::from_millis(1)).is_empty());
            now += seconds(wait);
            assert_eq!(restarts.due(now), [METER]);
            restarts.started(METER, now);
            assert!(restarts.due(now + seconds(1000)).is_empty() && restarts.next_due().is_none());
            now += seconds(59);
        }
        assert_eq!(wait_after(u32::MAX), LONGEST_WAIT);
    }

    #[test]
    fn one_that_ran_long_enough_starts_again_soon() {
        let mut restarts = Restarts::default();
        let now = Instant::now();
        for _ in 0..5 {
            restarts.failed(METER, now);
        }
        restarts.started(METER, now);
        restarts.failed(METER, now + RECOVERED);
        assert_eq!(restarts.next_due(), Some(now + RECOVERED + FIRST_WAIT));
    }

    #[test]
    fn failing_to_start_counts_too() {
        let mut restarts = Restarts::default();
        let now = Instant::now();
        restarts.failed(METER, now);
        restarts.failed(METER, now + seconds(1000));
        assert_eq!(restarts.next_due(), Some(now + seconds(1002)));
    }

    #[test]
    fn each_is_counted_apart_and_can_be_forgotten() {
        let mut restarts = Restarts::default();
        let now = Instant::now();
        restarts.failed(METER, now);
        restarts.failed(METER, now);
        restarts.failed(ScriptTarget::Background, now);
        restarts.started(ScriptTarget::Widget(7), now);
        assert_eq!(restarts.due(now + seconds(1)), [ScriptTarget::Background]);
        assert_eq!(restarts.due(now + seconds(2)), [ScriptTarget::Background, METER]);
        restarts.forget(ScriptTarget::Background);
        assert_eq!(restarts.next_due(), Some(now + seconds(2)));
        restarts.forget(METER);
        assert!(restarts.next_due().is_none());
    }
}
