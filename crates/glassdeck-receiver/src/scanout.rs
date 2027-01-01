//! What the next atomic commit carries and what waits behind it: a new background picture, a new key
//! effect picture or the effect layer taken off, and a redrawn key layer, in any mix. Pictures are named
//! by token, which no two share whatever their layer; the compositor carries out the effects.
//!
//! Changes wait for a deadline just before the next vblank and go up together in one commit, so a picture
//! never waits a whole vblank behind another layer's commit.

use std::time::Duration;

/// How long before a vblank everything waiting for it is committed: time to program the display.
const COMMIT_LEAD: Duration = Duration::from_millis(4);
/// A commit started closer to its vblank than this may miss it.
const COMMIT_TAKES: Duration = Duration::from_millis(2);
/// How long the last flip places the vblanks closely enough, as the panel's clock and the CPU's drift apart.
const VBLANKS_KNOWN_FOR: Duration = Duration::from_millis(500);

/// What a commit does to the key effect layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectsChange {
    Show(u64),
    Off,
}

/// One commit's contents. The key layer is double-buffered, so `keys` means "show the back buffer".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    pub background: Option<u64>,
    pub effects: Option<EffectsChange>,
    pub keys: bool,
}

impl Update {
    const NOTHING: Self = Self { background: None, effects: None, keys: false };

    fn of(change: Change) -> Self {
        Self::NOTHING.absorb(change).0
    }

    /// What's left to commit once the screen is as `on_screen` says. Taking off key effects that aren't on
    /// changes nothing, and a commit that changes nothing touches no CRTC, so the display refuses its page
    /// flip event.
    fn left_to_do(self, on_screen: OnScreen) -> Option<Self> {
        let effects = match self.effects {
            Some(EffectsChange::Off) if on_screen.effects.is_none() => None,
            other => other,
        };
        Some(Self { effects, ..self }).filter(|left| *left != Self::NOTHING)
    }

    /// Folds a newer change into a waiting update; a picture it replaces is returned to be dropped.
    fn absorb(self, newer: Change) -> (Self, Option<u64>) {
        match newer {
            Change::Background(token) => (Self { background: Some(token), ..self }, self.background),
            Change::Effects(change) => {
                let replaced = match self.effects {
                    Some(EffectsChange::Show(token)) => Some(token),
                    Some(EffectsChange::Off) | None => None,
                };
                (Self { effects: Some(change), ..self }, replaced)
            }
            Change::Keys => (Self { keys: true, ..self }, None),
        }
    }
}

#[derive(Clone, Copy)]
enum Change {
    Background(u64),
    Effects(EffectsChange),
    Keys,
}

/// The picture each layer shows, by token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct OnScreen {
    pub background: Option<u64>,
    pub effects: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scanout {
    /// Nothing waits and no commit is in flight. What's on screen stays until something newer replaces it.
    Steady { on_screen: OnScreen },
    /// Changes wait for the next deadline, with no commit in flight.
    Waiting { on_screen: OnScreen, next: Update },
    /// A commit waits for vblank, and what changed since waits for the deadline after it.
    Flipping { on_screen: OnScreen, incoming: Update, queued: Option<Update> },
}

impl Scanout {
    pub const BLANK: Scanout = Scanout::Steady { on_screen: OnScreen { background: None, effects: None } };

    pub fn waits_for_deadline(&self) -> bool {
        matches!(self, Scanout::Waiting { .. })
    }

    /// Whether the key layer's back buffer waits to go up or is on its way, so nothing may draw into it.
    pub fn holds_back_buffer(&self) -> bool {
        match self {
            Scanout::Steady { .. } => false,
            Scanout::Waiting { next, .. } => next.keys,
            Scanout::Flipping { incoming, queued, .. } => incoming.keys || queued.is_some_and(|queued| queued.keys),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A background picture
    Submitted(u64),
    /// A key effect picture
    EffectsSubmitted(u64),
    /// The key effects have nothing to show
    EffectsOff,
    /// The key layer's back buffer is drawn, ready to show
    KeysChanged,
    FlipDone,
    /// The time to commit what waits for the next vblank
    Deadline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Put this update on screen with a non-blocking commit
    Commit(Update),
    /// This picture reached the screen
    Presented(u64),
    /// This picture left the screen; free its framebuffer and buffer
    Release(u64),
    /// A newer picture replaced this one before it was ever committed
    Drop(u64),
    /// The key layer's back buffer is now on screen, so the buffers swap roles
    KeysFlipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlipWithoutCommit;

impl std::fmt::Display for FlipWithoutCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the display reported a page flip that wasn't committed")
    }
}

impl std::error::Error for FlipWithoutCommit {}

/// Every move between scanout states goes through here; the test walks the full table.
pub fn step(state: Scanout, event: Event) -> Result<(Scanout, Vec<Effect>), FlipWithoutCommit> {
    use Scanout::{Flipping, Steady, Waiting};
    let change = match event {
        Event::Submitted(token) => Change::Background(token),
        Event::EffectsSubmitted(token) => Change::Effects(EffectsChange::Show(token)),
        Event::EffectsOff => Change::Effects(EffectsChange::Off),
        Event::KeysChanged => Change::Keys,
        Event::FlipDone => {
            let Flipping { on_screen, incoming, queued } = state else { return Err(FlipWithoutCommit) };
            return Ok(flipped(on_screen, incoming, queued));
        }
        Event::Deadline => return Ok(deadline(state)),
    };
    Ok(match state {
        Steady { on_screen } => match Update::of(change).left_to_do(on_screen) {
            Some(next) => (Waiting { on_screen, next }, vec![]),
            None => (state, vec![]),
        },
        Waiting { on_screen, next } => {
            let (next, dropped) = next.absorb(change);
            (Waiting { on_screen, next }, dropped.map(Effect::Drop).into_iter().collect())
        }
        Flipping { on_screen, incoming, queued } => {
            let (queued, dropped) = match queued {
                Some(waiting) => waiting.absorb(change),
                None => (Update::of(change), None),
            };
            (Flipping { on_screen, incoming, queued: Some(queued) }, dropped.map(Effect::Drop).into_iter().collect())
        }
    })
}

/// What waits goes up, unless it no longer changes anything. With nothing waiting, or a commit still in
/// flight, a deadline does nothing: what's queued behind a late flip waits for the deadline after it.
fn deadline(state: Scanout) -> (Scanout, Vec<Effect>) {
    match state {
        Scanout::Waiting { on_screen, next } => match next.left_to_do(on_screen) {
            Some(update) => (Scanout::Flipping { on_screen, incoming: update, queued: None }, vec![Effect::Commit(update)]),
            None => (Scanout::Steady { on_screen }, vec![]),
        },
        Scanout::Steady { .. } | Scanout::Flipping { .. } => (state, vec![]),
    }
}

/// `incoming` reached the screen: what it replaced is let go of, and what was queued waits for the next deadline.
fn flipped(before: OnScreen, incoming: Update, queued: Option<Update>) -> (Scanout, Vec<Effect>) {
    let mut effects = Vec::new();
    let mut on_screen = before;
    if let Some(token) = incoming.background {
        effects.push(Effect::Presented(token));
        effects.extend(before.background.map(Effect::Release));
        on_screen.background = Some(token);
    }
    if let Some(change) = incoming.effects {
        let shown = match change {
            EffectsChange::Show(token) => Some(token),
            EffectsChange::Off => None,
        };
        effects.extend(shown.map(Effect::Presented));
        effects.extend(before.effects.map(Effect::Release));
        on_screen.effects = shown;
    }
    if incoming.keys {
        effects.push(Effect::KeysFlipped);
    }
    match queued.and_then(|next| next.left_to_do(on_screen)) {
        Some(next) => (Scanout::Waiting { on_screen, next }, effects),
        None => (Scanout::Steady { on_screen }, effects),
    }
}

/// The time between vblanks: every pixel of every line, blank ones too, at the pixel clock.
pub fn vblank_every(clock_khz: u32, htotal: u16, vtotal: u16) -> Option<Duration> {
    (clock_khz > 0)
        .then(|| Duration::from_nanos(u64::from(htotal) * u64::from(vtotal) * 1_000_000 / u64::from(clock_khz)))
        .filter(|every| !every.is_zero())
}

/// When to commit what waits, and the vblank it's for, on CLOCK_MONOTONIC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextCommit {
    pub at: Duration,
    /// None when no recent flip says where the vblanks fall, so the commit goes at once.
    pub for_vblank: Option<Duration>,
}

/// `COMMIT_LEAD` before the first vblank a commit started now can still make, or now once that has passed.
/// `every` is never zero: it comes from `vblank_every`.
pub fn next_commit(now: Duration, last_vblank: Option<Duration>, every: Duration) -> NextCommit {
    let Some(last) = last_vblank.filter(|last| now.saturating_sub(*last) < VBLANKS_KNOWN_FOR) else {
        return NextCommit { at: now, for_vblank: None };
    };
    let periods = (now + COMMIT_TAKES).saturating_sub(last).as_nanos() / every.as_nanos() + 1;
    let vblank = last + every * u32::try_from(periods).expect("a recent vblank is few vblanks back");
    NextCommit { at: vblank.saturating_sub(COMMIT_LEAD).max(now), for_vblank: Some(vblank) }
}

/// Whether a flip at `flipped` came after the vblank its commit was for.
fn missed(flipped: Duration, for_vblank: Duration, every: Duration) -> bool {
    flipped > for_vblank + every / 2
}

/// How the commits flipped since the last report went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitTally {
    aimed: u32,
    missed: u32,
    at_once: u32,
}

impl CommitTally {
    /// This tally and one more flip, of a commit that was for `for_vblank` or, with None, went at once.
    pub fn flipped(self, flipped: Duration, for_vblank: Option<Duration>, every: Duration) -> Self {
        match for_vblank {
            Some(vblank) => Self { aimed: self.aimed + 1, missed: self.missed + u32::from(missed(flipped, vblank, every)), ..self },
            None => Self { at_once: self.at_once + 1, ..self },
        }
    }

    pub fn summary(self) -> Option<String> {
        (self != Self::default()).then(|| {
            format!("display commits: {} at their deadline, {} of them a vblank late; {} at once", self.aimed, self.missed, self.at_once)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Effect::{Commit, Drop, KeysFlipped, Presented, Release};
    use super::EffectsChange::{Off, Show};
    use super::Scanout::{Flipping, Steady, Waiting};
    use super::*;

    fn shown(background: Option<u64>, effects: Option<u64>) -> OnScreen {
        OnScreen { background, effects }
    }

    fn video(token: u64) -> Update {
        Update { background: Some(token), effects: None, keys: false }
    }

    const KEYS: Update = Update { background: None, effects: None, keys: true };

    fn effects(change: EffectsChange) -> Update {
        Update { background: None, effects: Some(change), keys: false }
    }

    fn flipping(on_screen: OnScreen, incoming: Update, queued: Option<Update>) -> Scanout {
        Flipping { on_screen, incoming, queued }
    }

    fn waiting(on_screen: OnScreen, next: Update) -> Scanout {
        Waiting { on_screen, next }
    }

    type Move = (Scanout, Event, Result<(Scanout, Vec<Effect>), FlipWithoutCommit>);

    #[test]
    fn walks_the_whole_transition_table() {
        let none = shown(None, None);
        let both = |token| Update { background: Some(token), effects: None, keys: true };
        let table: Vec<Move> = vec![
            (Scanout::BLANK, Event::Submitted(1), Ok((waiting(none, video(1)), vec![]))),
            (Steady { on_screen: shown(Some(1), None) }, Event::Submitted(2), Ok((waiting(shown(Some(1), None), video(2)), vec![]))),
            (Steady { on_screen: shown(Some(1), None) }, Event::KeysChanged, Ok((waiting(shown(Some(1), None), KEYS), vec![]))),
            (Scanout::BLANK, Event::EffectsSubmitted(5), Ok((waiting(none, effects(Show(5))), vec![]))),
            (Steady { on_screen: shown(None, Some(5)) }, Event::EffectsOff, Ok((waiting(shown(None, Some(5)), effects(Off)), vec![]))),
            (Scanout::BLANK, Event::EffectsOff, Ok((Scanout::BLANK, vec![]))),
            (Steady { on_screen: shown(Some(1), None) }, Event::Deadline, Ok((Steady { on_screen: shown(Some(1), None) }, vec![]))),
            (Scanout::BLANK, Event::FlipDone, Err(FlipWithoutCommit)),
            (Steady { on_screen: shown(Some(1), Some(5)) }, Event::FlipDone, Err(FlipWithoutCommit)),
            (waiting(none, video(1)), Event::Submitted(2), Ok((waiting(none, video(2)), vec![Drop(1)]))),
            (waiting(none, video(1)), Event::KeysChanged, Ok((waiting(none, both(1)), vec![]))),
            (waiting(none, KEYS), Event::KeysChanged, Ok((waiting(none, KEYS), vec![]))),
            (waiting(none, effects(Show(7))), Event::EffectsSubmitted(8), Ok((waiting(none, effects(Show(8))), vec![Drop(7)]))),
            (waiting(none, effects(Show(7))), Event::EffectsOff, Ok((waiting(none, effects(Off)), vec![Drop(7)]))),
            (waiting(none, effects(Off)), Event::EffectsSubmitted(8), Ok((waiting(none, effects(Show(8))), vec![]))),
            (
                waiting(none, video(2)),
                Event::EffectsSubmitted(8),
                Ok((waiting(none, Update { background: Some(2), effects: Some(Show(8)), keys: false }), vec![])),
            ),
            (waiting(none, video(1)), Event::FlipDone, Err(FlipWithoutCommit)),
            (waiting(shown(Some(1), None), video(2)), Event::Deadline, Ok((flipping(shown(Some(1), None), video(2), None), vec![Commit(video(2))]))),
            (waiting(none, effects(Off)), Event::Deadline, Ok((Scanout::BLANK, vec![]))),
            (
                waiting(none, Update { background: None, effects: Some(Off), keys: true }),
                Event::Deadline,
                Ok((flipping(none, KEYS, None), vec![Commit(KEYS)])),
            ),
            (flipping(none, video(1), None), Event::EffectsOff, Ok((flipping(none, video(1), Some(effects(Off))), vec![]))),
            (flipping(shown(Some(1), None), video(2), None), Event::Submitted(3), Ok((flipping(shown(Some(1), None), video(2), Some(video(3))), vec![]))),
            (flipping(shown(Some(1), None), video(2), None), Event::KeysChanged, Ok((flipping(shown(Some(1), None), video(2), Some(KEYS)), vec![]))),
            (flipping(shown(Some(1), None), video(2), Some(video(3))), Event::Submitted(4), Ok((flipping(shown(Some(1), None), video(2), Some(video(4))), vec![Drop(3)]))),
            (flipping(shown(Some(1), None), video(2), Some(video(3))), Event::KeysChanged, Ok((flipping(shown(Some(1), None), video(2), Some(both(3))), vec![]))),
            (flipping(none, KEYS, Some(KEYS)), Event::Submitted(5), Ok((flipping(none, KEYS, Some(both(5))), vec![]))),
            (flipping(none, KEYS, Some(both(5))), Event::Submitted(6), Ok((flipping(none, KEYS, Some(both(6))), vec![Drop(5)]))),
            (flipping(none, KEYS, Some(both(5))), Event::KeysChanged, Ok((flipping(none, KEYS, Some(both(5))), vec![]))),
            (flipping(none, KEYS, None), Event::EffectsSubmitted(7), Ok((flipping(none, KEYS, Some(effects(Show(7)))), vec![]))),
            (flipping(none, KEYS, Some(effects(Show(7)))), Event::EffectsSubmitted(8), Ok((flipping(none, KEYS, Some(effects(Show(8)))), vec![Drop(7)]))),
            (flipping(none, KEYS, Some(effects(Show(7)))), Event::EffectsOff, Ok((flipping(none, KEYS, Some(effects(Off))), vec![Drop(7)]))),
            (flipping(none, KEYS, Some(effects(Off))), Event::EffectsSubmitted(8), Ok((flipping(none, KEYS, Some(effects(Show(8)))), vec![]))),
            (
                flipping(none, KEYS, Some(video(2))),
                Event::EffectsSubmitted(8),
                Ok((flipping(none, KEYS, Some(Update { background: Some(2), effects: Some(Show(8)), keys: false })), vec![])),
            ),
            (flipping(shown(Some(1), None), video(2), Some(video(3))), Event::Deadline, Ok((flipping(shown(Some(1), None), video(2), Some(video(3))), vec![]))),
            (flipping(none, video(1), Some(effects(Off))), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![Presented(1)]))),
            (
                flipping(none, video(1), Some(Update { background: Some(2), effects: Some(Off), keys: false })),
                Event::FlipDone,
                Ok((waiting(shown(Some(1), None), video(2)), vec![Presented(1)])),
            ),
            (
                flipping(shown(Some(1), Some(5)), effects(Show(6)), Some(effects(Off))),
                Event::FlipDone,
                Ok((waiting(shown(Some(1), Some(6)), effects(Off)), vec![Presented(6), Release(5)])),
            ),
            (flipping(none, video(1), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![Presented(1)]))),
            (flipping(shown(Some(1), None), video(2), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(2), None) }, vec![Presented(2), Release(1)]))),
            (
                flipping(shown(Some(1), None), video(2), Some(video(3))),
                Event::FlipDone,
                Ok((waiting(shown(Some(2), None), video(3)), vec![Presented(2), Release(1)])),
            ),
            (flipping(shown(Some(1), None), KEYS, None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![KeysFlipped]))),
            (
                flipping(shown(Some(1), None), both(2), Some(KEYS)),
                Event::FlipDone,
                Ok((waiting(shown(Some(2), None), KEYS), vec![Presented(2), Release(1), KeysFlipped])),
            ),
            (flipping(shown(Some(1), None), effects(Show(5)), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), Some(5)) }, vec![Presented(5)]))),
            (flipping(shown(Some(1), Some(5)), effects(Show(6)), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), Some(6)) }, vec![Presented(6), Release(5)]))),
            (flipping(shown(Some(1), Some(6)), effects(Off), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![Release(6)]))),
            (
                flipping(shown(Some(1), Some(5)), Update { background: Some(2), effects: Some(Show(6)), keys: true }, None),
                Event::FlipDone,
                Ok((Steady { on_screen: shown(Some(2), Some(6)) }, vec![Presented(2), Release(1), Presented(6), Release(5), KeysFlipped])),
            ),
        ];
        for (from, event, expected) in table {
            assert_eq!(step(from, event), expected, "from {from:?} on {event:?}");
        }
    }

    #[test]
    fn only_a_deadline_commits() {
        let updates = [video(2), KEYS, effects(Show(3)), effects(Off)];
        let mut states = vec![Steady { on_screen: shown(Some(1), Some(9)) }];
        for update in updates {
            states.push(waiting(shown(Some(1), Some(9)), update));
            states.push(flipping(shown(Some(1), Some(9)), update, None));
            states.extend(updates.map(|queued| flipping(shown(Some(1), Some(9)), update, Some(queued))));
        }
        for state in states {
            for event in [Event::Submitted(4), Event::EffectsSubmitted(5), Event::EffectsOff, Event::KeysChanged, Event::FlipDone] {
                if let Ok((_, effects)) = step(state, event) {
                    assert!(!effects.iter().any(|effect| matches!(effect, Commit(_))), "{state:?} committed on {event:?}");
                }
            }
        }
    }

    #[test]
    fn the_back_buffer_is_held_from_when_it_waits_to_go_up_until_it_flips() {
        let on_screen = shown(Some(1), None);
        assert!(!Steady { on_screen }.holds_back_buffer());
        assert!(!waiting(on_screen, video(2)).holds_back_buffer());
        assert!(waiting(on_screen, KEYS).holds_back_buffer());
        assert!(!flipping(on_screen, video(2), None).holds_back_buffer());
        assert!(!flipping(on_screen, video(2), Some(video(3))).holds_back_buffer());
        assert!(flipping(on_screen, KEYS, None).holds_back_buffer());
        assert!(flipping(on_screen, video(2), Some(KEYS)).holds_back_buffer());
    }

    #[test]
    fn what_waits_for_a_flip_goes_at_the_next_deadline_less_what_the_flip_did() {
        let updates = [video(2), KEYS, effects(Show(3)), effects(Off)];
        for incoming in updates {
            for queued in [None].into_iter().chain(updates.map(Some)) {
                let state = flipping(shown(Some(1), Some(9)), incoming, queued);
                for event in [Event::Submitted(4), Event::EffectsSubmitted(5), Event::EffectsOff, Event::KeysChanged] {
                    let (changed, _) = step(state, event).unwrap();
                    let Flipping { queued: Some(waiting), .. } = changed else { panic!("{event:?} waits behind {state:?}") };
                    let already_off = incoming.effects == Some(Off) && waiting.effects == Some(Off);
                    let expected = if already_off { Update { effects: None, ..waiting } } else { waiting };
                    let (flipped, _) = step(changed, Event::FlipDone).unwrap();
                    let (_, effects) = step(flipped, Event::Deadline).unwrap();
                    let commits: Vec<Update> = effects.iter().filter_map(|effect| if let Commit(update) = effect { Some(*update) } else { None }).collect();
                    let wanted = if expected == Update::NOTHING { vec![] } else { vec![expected] };
                    assert_eq!(commits, wanted, "{state:?} then {event:?}");
                }
            }
        }
    }

    const EVERY: Duration = Duration::from_nanos(16_666_666);

    fn ms(ms: f64) -> Duration {
        Duration::from_secs_f64(ms / 1000.0)
    }

    #[test]
    fn a_commit_goes_its_lead_before_the_first_vblank_it_can_make() {
        let last = Duration::from_secs(100);
        let next = last + EVERY;
        assert_eq!(next_commit(last + ms(5.0), Some(last), EVERY), NextCommit { at: next - COMMIT_LEAD, for_vblank: Some(next) });
        assert_eq!(next_commit(next - ms(3.0), Some(last), EVERY), NextCommit { at: next - ms(3.0), for_vblank: Some(next) }, "inside the lead, it goes at once");
        assert_eq!(
            next_commit(next - ms(1.0), Some(last), EVERY),
            NextCommit { at: next + EVERY - COMMIT_LEAD, for_vblank: Some(next + EVERY) },
            "too close to make it, so the one after"
        );
        assert_eq!(next_commit(last + ms(40.0), Some(last), EVERY).for_vblank, Some(last + EVERY * 3));
    }

    #[test]
    fn without_a_recent_flip_a_commit_goes_at_once() {
        let now = Duration::from_secs(100);
        assert_eq!(next_commit(now, None, EVERY), NextCommit { at: now, for_vblank: None });
        assert_eq!(next_commit(now, Some(now - VBLANKS_KNOWN_FOR), EVERY), NextCommit { at: now, for_vblank: None });
        assert!(next_commit(now, Some(now - VBLANKS_KNOWN_FOR + ms(1.0)), EVERY).for_vblank.is_some());
    }

    #[test]
    fn the_tally_counts_flips_a_vblank_late_and_commits_that_went_at_once() {
        let vblank = Duration::from_secs(100);
        assert_eq!(CommitTally::default().summary(), None);
        let tally = CommitTally::default()
            .flipped(vblank + ms(0.2), Some(vblank), EVERY)
            .flipped(vblank + EVERY, Some(vblank), EVERY)
            .flipped(vblank, None, EVERY);
        assert_eq!(tally, CommitTally { aimed: 2, missed: 1, at_once: 1 });
        assert_eq!(tally.summary().as_deref(), Some("display commits: 2 at their deadline, 1 of them a vblank late; 1 at once"));
    }

    #[test]
    fn vblanks_come_at_the_mode_s_pixel_clock() {
        assert_eq!(vblank_every(148_500, 2200, 1125), Some(Duration::from_nanos(16_666_666)));
        assert_eq!(vblank_every(0, 2200, 1125), None);
    }
}
