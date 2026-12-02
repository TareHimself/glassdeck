//! Which feed's pictures go on screen while one source replaces another. What's on screen keeps
//! playing until the next one's first picture takes its place.

use crate::mailbox::FeedId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switching {
    /// `shown`'s pictures go on screen.
    Steady { shown: Option<FeedId> },
    /// `incoming` started; `shown` stays on screen until `incoming` has a picture.
    Waiting { shown: Option<FeedId>, incoming: FeedId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A feed started that takes over the screen once it has a picture
    Expect(FeedId),
    /// What was expected isn't coming: what's on screen stays
    Cancel,
    /// A picture arrived from this feed
    Picture(FeedId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Put the picture on screen as usual
    Show,
    /// Put the picture on screen in place of what's there. Once it's up, its feed owns the screen, and
    /// whatever it replaced can stop.
    TakeOver,
    /// Throw the picture away: its feed isn't on screen and isn't coming
    Drop,
}

impl Switching {
    pub const BLANK: Switching = Switching::Steady { shown: None };

    /// Whether the screen is waiting for a new feed's first picture.
    pub fn waiting(self) -> bool {
        matches!(self, Switching::Waiting { .. })
    }
}

/// Every change goes through here; the test walks the full table.
pub fn step(state: Switching, event: Event) -> (Switching, Option<Effect>) {
    use Effect::{Drop, Show, TakeOver};
    use Switching::{Steady, Waiting};
    match (state, event) {
        (Steady { shown }, Event::Expect(feed)) if shown == Some(feed) => (state, None),
        (Steady { shown }, Event::Expect(feed)) => (Waiting { shown, incoming: feed }, None),
        (Steady { shown }, Event::Picture(feed)) if shown == Some(feed) => (state, Some(Show)),
        (Steady { .. }, Event::Picture(_)) => (state, Some(Drop)),
        (Steady { .. }, Event::Cancel) => (state, None),
        (Waiting { shown, .. }, Event::Cancel) => (Steady { shown }, None),

        (Waiting { incoming, .. }, Event::Expect(feed)) if incoming == feed => (state, None),
        (Waiting { shown, .. }, Event::Expect(feed)) if shown == Some(feed) => (Steady { shown }, None),
        (Waiting { shown, .. }, Event::Expect(feed)) => (Waiting { shown, incoming: feed }, None),
        (Waiting { incoming, .. }, Event::Picture(feed)) if incoming == feed => (Steady { shown: Some(feed) }, Some(TakeOver)),
        (Waiting { shown, .. }, Event::Picture(feed)) if shown == Some(feed) => (state, Some(Show)),
        (Waiting { .. }, Event::Picture(_)) => (state, Some(Drop)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_whole_table() {
        use Effect::{Drop, Show, TakeOver};
        use Event::{Cancel, Expect, Picture};
        use Switching::{Steady, Waiting};
        let [a, b, c] = [FeedId::for_test(1), FeedId::for_test(2), FeedId::for_test(3)];
        let table: Vec<(Switching, Event, (Switching, Option<Effect>))> = vec![
            (Switching::BLANK, Expect(a), (Waiting { shown: None, incoming: a }, None)),
            (Steady { shown: Some(a) }, Expect(a), (Steady { shown: Some(a) }, None)),
            (Steady { shown: Some(a) }, Expect(b), (Waiting { shown: Some(a), incoming: b }, None)),
            (Steady { shown: Some(a) }, Picture(a), (Steady { shown: Some(a) }, Some(Show))),
            (Steady { shown: Some(a) }, Picture(b), (Steady { shown: Some(a) }, Some(Drop))),
            (Switching::BLANK, Picture(a), (Switching::BLANK, Some(Drop))),
            (Waiting { shown: Some(a), incoming: b }, Expect(b), (Waiting { shown: Some(a), incoming: b }, None)),
            (Waiting { shown: Some(a), incoming: b }, Expect(a), (Steady { shown: Some(a) }, None)),
            (Waiting { shown: Some(a), incoming: b }, Expect(c), (Waiting { shown: Some(a), incoming: c }, None)),
            (Waiting { shown: None, incoming: b }, Expect(c), (Waiting { shown: None, incoming: c }, None)),
            (Waiting { shown: Some(a), incoming: b }, Picture(b), (Steady { shown: Some(b) }, Some(TakeOver))),
            (Waiting { shown: Some(a), incoming: b }, Picture(a), (Waiting { shown: Some(a), incoming: b }, Some(Show))),
            (Waiting { shown: Some(a), incoming: b }, Picture(c), (Waiting { shown: Some(a), incoming: b }, Some(Drop))),
            (Steady { shown: Some(a) }, Cancel, (Steady { shown: Some(a) }, None)),
            (Waiting { shown: Some(a), incoming: b }, Cancel, (Steady { shown: Some(a) }, None)),
            (Waiting { shown: None, incoming: b }, Cancel, (Switching::BLANK, None)),
        ];
        for (from, event, expected) in table {
            assert_eq!(step(from, event), expected, "from {from:?} on {event:?}");
        }
    }

    #[test]
    fn only_a_wait_for_a_first_picture_counts_as_waiting() {
        let (a, b) = (FeedId::for_test(1), FeedId::for_test(2));
        assert!(Switching::Waiting { shown: Some(a), incoming: b }.waiting());
        assert!(!Switching::Steady { shown: Some(a) }.waiting());
    }
}
