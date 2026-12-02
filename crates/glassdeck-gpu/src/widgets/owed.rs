//! What the GPU still owes Murrine: one event for each job it queued whose event it hasn't taken.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owed {
    /// Every job was queued.
    Exactly(u8),
    /// Queuing them failed partway, so some may not have been.
    AtMost(u8),
}

impl Owed {
    pub const NONE: Owed = Owed::Exactly(0);

    pub fn count(self) -> u8 {
        match self {
            Owed::Exactly(count) | Owed::AtMost(count) => count,
        }
    }

    /// After taking one event
    pub fn took_one(self) -> Self {
        match self {
            Owed::Exactly(count) => Owed::Exactly(count.saturating_sub(1)),
            Owed::AtMost(count) => Owed::AtMost(count.saturating_sub(1)),
        }
    }

    /// Whether nothing of these can still be on the GPU once no event has come for longer than the kernel
    /// lets a job run. Jobs that are owed for certain would have sent theirs by then, even stopped.
    pub fn settled_by_silence(self) -> bool {
        matches!(self, Owed::Exactly(0) | Owed::AtMost(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_event_settles_one_job() {
        let mut owed = Owed::Exactly(3);
        for left in [2, 1, 0, 0] {
            owed = owed.took_one();
            assert_eq!(owed.count(), left);
        }
        assert_eq!(owed, Owed::NONE);
        assert_eq!(Owed::AtMost(1).took_one(), Owed::AtMost(0));
    }

    #[test]
    fn silence_only_settles_jobs_that_may_never_have_been_queued() {
        assert!(Owed::NONE.settled_by_silence());
        assert!(!Owed::Exactly(1).settled_by_silence(), "a queued job always sends its event, so it's still running");
        assert!(Owed::AtMost(4).settled_by_silence(), "these may never have been queued");
        assert!(Owed::AtMost(0).settled_by_silence());
    }
}
