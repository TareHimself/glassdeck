//! Which feed's pictures go on screen while one source replaces another. What's on screen keeps
//! playing until the next one's first picture, which takes over with a crossfade where the display
//! can do one; only then does the old one stop.

use std::fmt;

use crate::mailbox::FeedId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switching {
    /// `shown`'s pictures go on screen.
    Steady { shown: Option<FeedId> },
    /// `incoming` started; `shown` stays on screen until `incoming` has a picture.
    Waiting { shown: Option<FeedId>, incoming: FeedId },
    /// `to`'s first picture is on screen, and what was there is fading out.
    Fading { to: FeedId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A feed started that takes over the screen once it has a picture
    Expect(FeedId),
    /// What was expected isn't coming: what's on screen stays
    Cancel,
    /// A picture arrived from this feed
    Picture(FeedId),
    /// The compositor finished the crossfade
    Faded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Put the picture on screen as usual
    Show,
    /// Put the picture on screen in place of what's there, crossfading if the display can
    TakeOver,
    /// Throw the picture away: its feed isn't on screen and isn't coming
    Drop,
    /// This feed owns the screen now, so whatever it replaced can stop
    Replaced(FeedId),
}

/// What the director hears from the screen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenNews {
    /// The feed's first picture went up
    FirstPicture(FeedId),
    /// The feed owns the screen now, so whatever it replaced can stop
    Owner(FeedId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FadedWithoutFade;

impl fmt::Display for FadedWithoutFade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a crossfade finished while none was running")
    }
}

impl std::error::Error for FadedWithoutFade {}

impl Switching {
    pub const BLANK: Switching = Switching::Steady { shown: None };

    /// Whether the screen is waiting for a new feed's first picture.
    pub fn waiting(self) -> bool {
        matches!(self, Switching::Waiting { .. })
    }
}

/// Every change goes through here; the test walks the full table.
pub fn step(state: Switching, event: Event) -> Result<(Switching, Vec<Effect>), FadedWithoutFade> {
    use Effect::{Drop, Replaced, Show, TakeOver};
    use Switching::{Fading, Steady, Waiting};
    Ok(match (state, event) {
        (Steady { shown }, Event::Expect(feed)) if shown == Some(feed) => (state, vec![]),
        (Steady { shown }, Event::Expect(feed)) => (Waiting { shown, incoming: feed }, vec![]),
        (Steady { shown }, Event::Picture(feed)) if shown == Some(feed) => (state, vec![Show]),
        (Steady { .. }, Event::Picture(_)) => (state, vec![Drop]),
        (Steady { .. } | Fading { .. }, Event::Cancel) => (state, vec![]),
        (Waiting { shown, .. }, Event::Cancel) => (Steady { shown }, vec![]),

        (Waiting { incoming, .. }, Event::Expect(feed)) if incoming == feed => (state, vec![]),
        (Waiting { shown, .. }, Event::Expect(feed)) if shown == Some(feed) => (Steady { shown }, vec![]),
        (Waiting { shown, .. }, Event::Expect(feed)) => (Waiting { shown, incoming: feed }, vec![]),
        (Waiting { incoming, .. }, Event::Picture(feed)) if incoming == feed => (Fading { to: feed }, vec![TakeOver]),
        (Waiting { shown, .. }, Event::Picture(feed)) if shown == Some(feed) => (state, vec![Show]),
        (Waiting { .. }, Event::Picture(_)) => (state, vec![Drop]),

        (Fading { to }, Event::Expect(feed)) if to == feed => (state, vec![]),
        // What's fading in counts as shown, so what it replaces can stop.
        (Fading { to }, Event::Expect(feed)) => (Waiting { shown: Some(to), incoming: feed }, vec![Replaced(to)]),
        (Fading { to }, Event::Picture(feed)) if to == feed => (state, vec![Show]),
        (Fading { .. }, Event::Picture(_)) => (state, vec![Drop]),
        (Fading { to }, Event::Faded) => (Steady { shown: Some(to) }, vec![Replaced(to)]),

        (Steady { .. } | Waiting { .. }, Event::Faded) => return Err(FadedWithoutFade),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_whole_table() {
        use Effect::{Drop, Replaced, Show, TakeOver};
        use Event::{Cancel, Expect, Faded, Picture};
        use Switching::{Fading, Steady, Waiting};
        let [a, b, c] = [FeedId::for_test(1), FeedId::for_test(2), FeedId::for_test(3)];
        let table: Vec<(Switching, Event, Result<(Switching, Vec<Effect>), FadedWithoutFade>)> = vec![
            (Switching::BLANK, Expect(a), Ok((Waiting { shown: None, incoming: a }, vec![]))),
            (Steady { shown: Some(a) }, Expect(a), Ok((Steady { shown: Some(a) }, vec![]))),
            (Steady { shown: Some(a) }, Expect(b), Ok((Waiting { shown: Some(a), incoming: b }, vec![]))),
            (Steady { shown: Some(a) }, Picture(a), Ok((Steady { shown: Some(a) }, vec![Show]))),
            (Steady { shown: Some(a) }, Picture(b), Ok((Steady { shown: Some(a) }, vec![Drop]))),
            (Switching::BLANK, Picture(a), Ok((Switching::BLANK, vec![Drop]))),
            (Steady { shown: Some(a) }, Faded, Err(FadedWithoutFade)),
            (Waiting { shown: Some(a), incoming: b }, Expect(b), Ok((Waiting { shown: Some(a), incoming: b }, vec![]))),
            (Waiting { shown: Some(a), incoming: b }, Expect(a), Ok((Steady { shown: Some(a) }, vec![]))),
            (Waiting { shown: Some(a), incoming: b }, Expect(c), Ok((Waiting { shown: Some(a), incoming: c }, vec![]))),
            (Waiting { shown: None, incoming: b }, Expect(c), Ok((Waiting { shown: None, incoming: c }, vec![]))),
            (Waiting { shown: Some(a), incoming: b }, Picture(b), Ok((Fading { to: b }, vec![TakeOver]))),
            (Waiting { shown: Some(a), incoming: b }, Picture(a), Ok((Waiting { shown: Some(a), incoming: b }, vec![Show]))),
            (Waiting { shown: Some(a), incoming: b }, Picture(c), Ok((Waiting { shown: Some(a), incoming: b }, vec![Drop]))),
            (Waiting { shown: Some(a), incoming: b }, Faded, Err(FadedWithoutFade)),
            (Fading { to: b }, Expect(b), Ok((Fading { to: b }, vec![]))),
            (Fading { to: b }, Expect(c), Ok((Waiting { shown: Some(b), incoming: c }, vec![Replaced(b)]))),
            (Fading { to: b }, Picture(b), Ok((Fading { to: b }, vec![Show]))),
            (Fading { to: b }, Picture(a), Ok((Fading { to: b }, vec![Drop]))),
            (Fading { to: b }, Faded, Ok((Steady { shown: Some(b) }, vec![Replaced(b)]))),
            (Steady { shown: Some(a) }, Cancel, Ok((Steady { shown: Some(a) }, vec![]))),
            (Waiting { shown: Some(a), incoming: b }, Cancel, Ok((Steady { shown: Some(a) }, vec![]))),
            (Waiting { shown: None, incoming: b }, Cancel, Ok((Switching::BLANK, vec![]))),
            (Fading { to: b }, Cancel, Ok((Fading { to: b }, vec![]))),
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
        assert!(!Switching::Fading { to: b }.waiting());
    }
}
