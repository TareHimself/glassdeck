//! Which source is on screen while another replaces it. What's on screen keeps playing until the next
//! one's first picture is up in its place. The compose loop follows feeds through here, and the director
//! follows the sources behind them, each with the events it sees.

use crate::mailbox::FeedId;

/// Something whose pictures come in a feed.
pub trait Fed {
    fn feed(&self) -> FeedId;
}

impl Fed for FeedId {
    fn feed(&self) -> FeedId {
        *self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handover<T> {
    /// `shown`'s pictures go on screen.
    Steady { shown: Option<T> },
    /// `incoming` started; `shown` stays on screen until `incoming` has a picture.
    Waiting { shown: Option<T>, incoming: T },
    /// `incoming`'s first picture is on its way to the screen, in place of `replaced`'s.
    TakingOver { replaced: Option<T>, incoming: T },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<T> {
    /// A source started that takes over the screen once it has a picture
    Expect(T),
    /// What was expected isn't coming: what's on screen stays
    Cancel,
    /// The compose loop has a picture from this feed
    Picture(FeedId),
    /// The compose loop put a picture from this feed on screen
    Presented(FeedId),
    /// The director heard this feed's first picture is up in place of what was there
    TookOver(FeedId),
    /// The director's source for this feed stopped by itself, or is being stopped
    Stopped(FeedId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Put the picture on screen as usual
    Show,
    /// Put the picture on screen in place of what's there
    TakeOver,
    /// Throw the picture away: its feed isn't on screen and isn't coming
    Drop,
    /// What was coming is what's shown now
    Up,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Step<T> {
    pub handover: Handover<T>,
    pub effect: Option<Effect>,
    /// What's been replaced, or isn't coming after all, and can stop
    pub let_go: Vec<T>,
}

impl<T> Step<T> {
    fn to(handover: Handover<T>) -> Self {
        Self { handover, effect: None, let_go: Vec::new() }
    }

    fn with(self, effect: Effect) -> Self {
        Self { effect: Some(effect), ..self }
    }

    fn letting_go(self, let_go: impl IntoIterator<Item = T>) -> Self {
        Self { let_go: let_go.into_iter().collect(), ..self }
    }
}

impl<T> Default for Handover<T> {
    fn default() -> Self {
        Self::Steady { shown: None }
    }
}

impl<T> Handover<T> {
    /// What's on screen now.
    pub fn shown(&self) -> Option<&T> {
        match self {
            Self::Steady { shown } | Self::Waiting { shown, .. } => shown.as_ref(),
            Self::TakingOver { replaced, .. } => replaced.as_ref(),
        }
    }

    /// What's on its way to the screen.
    pub fn incoming(&self) -> Option<&T> {
        match self {
            Self::Steady { .. } => None,
            Self::Waiting { incoming, .. } | Self::TakingOver { incoming, .. } => Some(incoming),
        }
    }

    /// What's coming, or else what's shown.
    pub fn latest(&self) -> Option<&T> {
        self.incoming().or(self.shown())
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.incoming().into_iter().chain(self.shown())
    }

    /// Whether the screen is waiting for a new feed's first picture.
    pub fn waiting(&self) -> bool {
        matches!(self, Self::Waiting { .. })
    }
}

/// Every change goes through here; the test walks the full table.
pub fn step<T: Fed>(handover: Handover<T>, event: Event<T>) -> Step<T> {
    use Effect::{Drop, Show, TakeOver, Up};
    use Handover::{Steady, TakingOver, Waiting};
    let has = |one: &Option<T>, feed: FeedId| one.as_ref().is_some_and(|one| one.feed() == feed);
    match (handover, event) {
        (Steady { shown }, Event::Expect(new)) if has(&shown, new.feed()) => Step::to(Steady { shown }).letting_go([new]),
        (Steady { shown }, Event::Expect(new)) => Step::to(Waiting { shown, incoming: new }),
        (Waiting { shown, incoming }, Event::Expect(new)) if incoming.feed() == new.feed() => {
            Step::to(Waiting { shown, incoming }).letting_go([new])
        }
        (Waiting { shown, incoming }, Event::Expect(new)) if has(&shown, new.feed()) => Step::to(Steady { shown }).letting_go([incoming, new]),
        (Waiting { shown, incoming }, Event::Expect(new)) => Step::to(Waiting { shown, incoming: new }).letting_go([incoming]),
        (TakingOver { replaced, incoming }, Event::Expect(new)) if incoming.feed() == new.feed() => {
            Step::to(TakingOver { replaced, incoming }).letting_go([new])
        }
        (TakingOver { replaced, incoming }, Event::Expect(new)) => Step::to(Waiting { shown: Some(incoming), incoming: new }).letting_go(replaced),

        (Steady { shown }, Event::Cancel) => Step::to(Steady { shown }),
        (Waiting { shown, incoming }, Event::Cancel) => Step::to(Steady { shown }).letting_go([incoming]),
        (taking_over @ TakingOver { .. }, Event::Cancel) => Step::to(taking_over),

        (Steady { shown }, Event::Picture(feed)) if has(&shown, feed) => Step::to(Steady { shown }).with(Show),
        (steady @ Steady { .. }, Event::Picture(_)) => Step::to(steady).with(Drop),
        (Waiting { shown, incoming }, Event::Picture(feed)) if incoming.feed() == feed => {
            Step::to(TakingOver { replaced: shown, incoming }).with(TakeOver)
        }
        (Waiting { shown, incoming }, Event::Picture(feed)) if has(&shown, feed) => Step::to(Waiting { shown, incoming }).with(Show),
        (waiting @ Waiting { .. }, Event::Picture(_)) => Step::to(waiting).with(Drop),
        (TakingOver { replaced, incoming }, Event::Picture(feed)) if incoming.feed() == feed => {
            Step::to(TakingOver { replaced, incoming }).with(Show)
        }
        (taking_over @ TakingOver { .. }, Event::Picture(_)) => Step::to(taking_over).with(Drop),

        (TakingOver { replaced, incoming }, Event::Presented(feed)) if incoming.feed() == feed => {
            Step::to(Steady { shown: Some(incoming) }).with(Up).letting_go(replaced)
        }
        (handover, Event::Presented(_)) => Step::to(handover),

        (Steady { shown }, Event::TookOver(feed)) if has(&shown, feed) => Step::to(Steady { shown }),
        (Steady { shown }, Event::TookOver(_)) => Step::to(Steady { shown: None }).letting_go(shown),
        (Waiting { shown, incoming }, Event::TookOver(feed)) if incoming.feed() == feed => {
            Step::to(Steady { shown: Some(incoming) }).with(Up).letting_go(shown)
        }
        (Waiting { shown, incoming }, Event::TookOver(feed)) if has(&shown, feed) => Step::to(Waiting { shown, incoming }),
        (Waiting { shown, incoming }, Event::TookOver(_)) => Step::to(Waiting { shown: None, incoming }).letting_go(shown),
        (TakingOver { replaced, incoming }, Event::TookOver(feed)) if incoming.feed() == feed => {
            Step::to(Steady { shown: Some(incoming) }).with(Up).letting_go(replaced)
        }
        (TakingOver { replaced, incoming }, Event::TookOver(feed)) if has(&replaced, feed) => Step::to(TakingOver { replaced, incoming }),
        (TakingOver { replaced, incoming }, Event::TookOver(_)) => Step::to(TakingOver { replaced: None, incoming }).letting_go(replaced),

        (Steady { shown }, Event::Stopped(feed)) if has(&shown, feed) => Step::to(Steady { shown: None }).letting_go(shown),
        (steady @ Steady { .. }, Event::Stopped(_)) => Step::to(steady),
        (Waiting { shown, incoming }, Event::Stopped(feed)) if incoming.feed() == feed => Step::to(Steady { shown }).letting_go([incoming]),
        (Waiting { shown, incoming }, Event::Stopped(feed)) if has(&shown, feed) => Step::to(Waiting { shown: None, incoming }).letting_go(shown),
        (waiting @ Waiting { .. }, Event::Stopped(_)) => Step::to(waiting),
        (TakingOver { replaced, incoming }, Event::Stopped(feed)) if incoming.feed() == feed => {
            Step::to(Steady { shown: replaced }).letting_go([incoming])
        }
        (TakingOver { replaced, incoming }, Event::Stopped(feed)) if has(&replaced, feed) => {
            Step::to(TakingOver { replaced: None, incoming }).letting_go(replaced)
        }
        (taking_over @ TakingOver { .. }, Event::Stopped(_)) => Step::to(taking_over),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_whole_table() {
        use Effect::{Drop, Show, TakeOver, Up};
        use Event::{Cancel, Expect, Picture, Presented, Stopped, TookOver};
        use Handover::{Steady, TakingOver, Waiting};
        let [a, b, c] = [FeedId::for_test(1), FeedId::for_test(2), FeedId::for_test(3)];
        let blank = Steady { shown: None };
        let steady_a = Steady { shown: Some(a) };
        let steady_b = Steady { shown: Some(b) };
        let a_then_b = Waiting { shown: Some(a), incoming: b };
        let nothing_then_b = Waiting { shown: None, incoming: b };
        let b_over_a = TakingOver { replaced: Some(a), incoming: b };
        let b_over_nothing = TakingOver { replaced: None, incoming: b };
        let to = |handover, effect, let_go: &[FeedId]| Step { handover, effect, let_go: let_go.to_vec() };
        let table: Vec<(Handover<FeedId>, Event<FeedId>, Step<FeedId>)> = vec![
            (blank, Expect(a), to(Waiting { shown: None, incoming: a }, None, &[])),
            (steady_a, Expect(a), to(steady_a, None, &[a])),
            (steady_a, Expect(b), to(a_then_b, None, &[])),
            (a_then_b, Expect(b), to(a_then_b, None, &[b])),
            (a_then_b, Expect(a), to(steady_a, None, &[b, a])),
            (a_then_b, Expect(c), to(Waiting { shown: Some(a), incoming: c }, None, &[b])),
            (nothing_then_b, Expect(c), to(Waiting { shown: None, incoming: c }, None, &[b])),
            (b_over_a, Expect(b), to(b_over_a, None, &[b])),
            (b_over_a, Expect(c), to(Waiting { shown: Some(b), incoming: c }, None, &[a])),
            (b_over_a, Expect(a), to(Waiting { shown: Some(b), incoming: a }, None, &[a])),
            (steady_a, Cancel, to(steady_a, None, &[])),
            (a_then_b, Cancel, to(steady_a, None, &[b])),
            (nothing_then_b, Cancel, to(blank, None, &[b])),
            (b_over_a, Cancel, to(b_over_a, None, &[])),
            (steady_a, Picture(a), to(steady_a, Some(Show), &[])),
            (steady_a, Picture(b), to(steady_a, Some(Drop), &[])),
            (blank, Picture(a), to(blank, Some(Drop), &[])),
            (a_then_b, Picture(b), to(b_over_a, Some(TakeOver), &[])),
            (nothing_then_b, Picture(b), to(b_over_nothing, Some(TakeOver), &[])),
            (a_then_b, Picture(a), to(a_then_b, Some(Show), &[])),
            (a_then_b, Picture(c), to(a_then_b, Some(Drop), &[])),
            (b_over_a, Picture(b), to(b_over_a, Some(Show), &[])),
            (b_over_a, Picture(a), to(b_over_a, Some(Drop), &[])),
            (b_over_a, Presented(b), to(steady_b, Some(Up), &[a])),
            (b_over_nothing, Presented(b), to(steady_b, Some(Up), &[])),
            (b_over_a, Presented(a), to(b_over_a, None, &[])),
            (steady_a, Presented(a), to(steady_a, None, &[])),
            (a_then_b, Presented(a), to(a_then_b, None, &[])),
            (steady_a, TookOver(a), to(steady_a, None, &[])),
            (steady_a, TookOver(c), to(blank, None, &[a])),
            (a_then_b, TookOver(b), to(steady_b, Some(Up), &[a])),
            (a_then_b, TookOver(a), to(a_then_b, None, &[])),
            (a_then_b, TookOver(c), to(nothing_then_b, None, &[a])),
            (b_over_a, TookOver(b), to(steady_b, Some(Up), &[a])),
            (b_over_a, TookOver(a), to(b_over_a, None, &[])),
            (b_over_a, TookOver(c), to(b_over_nothing, None, &[a])),
            (steady_a, Stopped(a), to(blank, None, &[a])),
            (steady_a, Stopped(b), to(steady_a, None, &[])),
            (a_then_b, Stopped(b), to(steady_a, None, &[b])),
            (a_then_b, Stopped(a), to(nothing_then_b, None, &[a])),
            (a_then_b, Stopped(c), to(a_then_b, None, &[])),
            (b_over_a, Stopped(b), to(steady_a, None, &[b])),
            (b_over_a, Stopped(a), to(b_over_nothing, None, &[a])),
            (b_over_a, Stopped(c), to(b_over_a, None, &[])),
        ];
        for (from, event, expected) in table {
            assert_eq!(step(from, event), expected, "from {from:?} on {event:?}");
        }
    }

    #[test]
    fn only_a_wait_for_a_first_picture_counts_as_waiting() {
        let (a, b) = (FeedId::for_test(1), FeedId::for_test(2));
        assert!(Handover::Waiting { shown: Some(a), incoming: b }.waiting());
        assert!(!Handover::Steady { shown: Some(a) }.waiting());
        assert!(!Handover::TakingOver { replaced: Some(a), incoming: b }.waiting());
    }

    #[test]
    fn whats_coming_is_the_latest() {
        let (a, b) = (FeedId::for_test(1), FeedId::for_test(2));
        let waiting = Handover::Waiting { shown: Some(a), incoming: b };
        assert_eq!((waiting.shown(), waiting.incoming(), waiting.latest()), (Some(&a), Some(&b), Some(&b)));
        assert_eq!(waiting.iter().collect::<Vec<_>>(), [&b, &a]);
        let steady = Handover::Steady { shown: Some(a) };
        assert_eq!((steady.incoming(), steady.latest()), (None, Some(&a)));
    }
}
