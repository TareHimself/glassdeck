//! The background's pictures: whose go on screen while one background replaces another, and how late
//! they get there.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::handover::{self, Effect, Event, Handover};
use crate::mailbox::{FeedId, Timing};
use crate::presentation::Outcome;
use crate::stats::{FrameTimes, LatencyStats};

#[derive(Default)]
pub struct BackgroundPictures {
    feeds: Handover<FeedId>,
    /// Sent to the compositor, by token
    in_flight: HashMap<u64, (FeedId, Timing)>,
    latency: LatencyStats,
}

impl BackgroundPictures {
    pub fn switch(&mut self, event: Event<FeedId>) {
        self.feeds = handover::step(self.feeds, event).handover;
    }

    /// Whether a new background hasn't had a picture yet.
    pub fn waiting(&self) -> bool {
        self.feeds.waiting()
    }

    /// Counts pictures that newer ones replaced before they were sent.
    pub fn skipped(&mut self, count: u32) {
        self.latency = self.latency.replaced(count);
    }

    /// Whether a picture from `feed` goes on screen; if so, it's expected back as `token`.
    pub fn admit(&mut self, token: u64, feed: FeedId, timing: Timing) -> bool {
        let step = handover::step(self.feeds, Event::Picture(feed));
        self.feeds = step.handover;
        let shown = matches!(step.effect, Some(Effect::Show | Effect::TakeOver));
        if shown {
            self.in_flight.insert(token, (feed, timing));
        }
        shown
    }

    /// Records what became of a picture. Gives its feed when that has just replaced what was on screen.
    pub fn landed(&mut self, outcome: Outcome) -> Result<Option<FeedId>> {
        match outcome {
            Outcome::Presented { token, at_us } => {
                let (feed, timing) = self.in_flight.remove(&token).context("presented an unknown picture")?;
                self.record_latency(timing, at_us);
                let step = handover::step(self.feeds, Event::Presented(feed));
                self.feeds = step.handover;
                Ok((step.effect == Some(Effect::Up)).then_some(feed))
            }
            Outcome::Dropped { token } => {
                self.in_flight.remove(&token);
                self.skipped(1);
                Ok(None)
            }
        }
    }

    fn record_latency(&mut self, timing: Timing, displayed_us: u64) {
        self.latency = match timing {
            Timing::Live { capture_us, received_us, decoded_us } => self.latency.record(FrameTimes { capture_us, received_us, decoded_us, displayed_us }),
            Timing::Paced { late_us } => self.latency.record_paced(late_us),
        };
    }

    /// A line on the pictures of the last `elapsed`, if there were any; and starts over.
    pub fn take_summary(&mut self, elapsed: Duration) -> Option<String> {
        std::mem::take(&mut self.latency).summary(elapsed.as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACED: Timing = Timing::Paced { late_us: 0 };

    #[test]
    fn a_new_background_is_up_once_its_first_picture_is_presented() {
        let feed = FeedId::for_test(1);
        let mut background = BackgroundPictures::default();
        background.switch(Event::Expect(feed));
        assert!(background.waiting());
        assert!(background.admit(0, feed, PACED));
        assert!(!background.waiting());
        assert_eq!(background.landed(Outcome::Presented { token: 0, at_us: 0 }).unwrap(), Some(feed));

        assert!(background.admit(1, feed, PACED));
        assert_eq!(background.landed(Outcome::Presented { token: 1, at_us: 0 }).unwrap(), None, "it was up already");
    }

    #[test]
    fn pictures_of_a_background_that_isnt_coming_stay_off_the_screen() {
        let mut background = BackgroundPictures::default();
        assert!(!background.admit(0, FeedId::for_test(1), PACED));
        assert!(background.landed(Outcome::Presented { token: 0, at_us: 0 }).is_err(), "it was never sent");
    }

    #[test]
    fn dropped_pictures_count_as_skipped_and_the_summary_starts_over() {
        let feed = FeedId::for_test(1);
        let mut background = BackgroundPictures::default();
        background.switch(Event::Expect(feed));
        for token in 0..2 {
            assert!(background.admit(token, feed, PACED));
        }
        background.landed(Outcome::Dropped { token: 0 }).unwrap();
        background.landed(Outcome::Presented { token: 1, at_us: 0 }).unwrap();
        background.skipped(2);
        let summary = background.take_summary(Duration::from_secs(1)).unwrap();
        assert!(summary.ends_with("skipped 3"), "{summary}");
        assert_eq!(background.take_summary(Duration::from_secs(1)), None);
    }
}
