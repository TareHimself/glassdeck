//! What the next atomic commit carries and what waits behind it: a new background picture, a new key
//! effect picture or the effect layer taken off, and a redrawn key layer, in any mix. Pictures are named
//! by token, which no two share whatever their layer; the compositor carries out the effects.

use std::time::Duration;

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
    /// No commit in flight. What's on screen stays until something newer replaces it.
    Steady { on_screen: OnScreen },
    /// A commit waits for vblank, and at most one newer update waits behind it.
    Flipping { on_screen: OnScreen, incoming: Update, queued: Option<Update> },
}

impl Scanout {
    pub const BLANK: Scanout = Scanout::Steady { on_screen: OnScreen { background: None, effects: None } };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A background picture
    Submitted(u64),
    /// A key effect picture
    EffectsSubmitted(u64),
    /// The key effects have nothing to show
    EffectsOff,
    /// The key layer's back buffer has new content to show
    KeysChanged,
    FlipDone,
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
        write!(f, "the display reported a page flip nobody committed")
    }
}

impl std::error::Error for FlipWithoutCommit {}

/// Every move between scanout states goes through here; the test walks the full table.
pub fn step(state: Scanout, event: Event) -> Result<(Scanout, Vec<Effect>), FlipWithoutCommit> {
    use Scanout::{Flipping, Steady};
    let change = match event {
        Event::Submitted(token) => Change::Background(token),
        Event::EffectsSubmitted(token) => Change::Effects(EffectsChange::Show(token)),
        Event::EffectsOff => Change::Effects(EffectsChange::Off),
        Event::KeysChanged => Change::Keys,
        Event::FlipDone => {
            let Flipping { on_screen, incoming, queued } = state else { return Err(FlipWithoutCommit) };
            return Ok(flipped(on_screen, incoming, queued));
        }
    };
    Ok(match state {
        Steady { on_screen } => match Update::of(change).left_to_do(on_screen) {
            Some(update) => (Flipping { on_screen, incoming: update, queued: None }, vec![Effect::Commit(update)]),
            None => (state, vec![]),
        },
        Flipping { on_screen, incoming, queued } => {
            let (queued, dropped) = match queued {
                Some(waiting) => waiting.absorb(change),
                None => (Update::of(change), None),
            };
            (Flipping { on_screen, incoming, queued: Some(queued) }, dropped.map(Effect::Drop).into_iter().collect())
        }
    })
}

/// `incoming` reached the screen: what it replaced is let go of, and what was queued goes next.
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
        Some(next) => {
            effects.push(Effect::Commit(next));
            (Scanout::Flipping { on_screen, incoming: next, queued: None }, effects)
        }
        None => (Scanout::Steady { on_screen }, effects),
    }
}

/// The time between vblanks: every pixel of every line, blank ones too, at the pixel clock.
pub fn vblank_every(clock_khz: u32, htotal: u16, vtotal: u16) -> Option<Duration> {
    (clock_khz > 0).then(|| Duration::from_nanos(u64::from(htotal) * u64::from(vtotal) * 1_000_000 / u64::from(clock_khz)))
}

#[cfg(test)]
mod tests {
    use super::Effect::{Commit, Drop, KeysFlipped, Presented, Release};
    use super::EffectsChange::{Off, Show};
    use super::Scanout::{Flipping, Steady};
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

    #[test]
    fn walks_the_whole_transition_table() {
        let none = shown(None, None);
        let both = |token| Update { background: Some(token), effects: None, keys: true };
        let table: Vec<(Scanout, Event, Result<(Scanout, Vec<Effect>), FlipWithoutCommit>)> = vec![
            (Scanout::BLANK, Event::Submitted(1), Ok((flipping(none, video(1), None), vec![Commit(video(1))]))),
            (Steady { on_screen: shown(Some(1), None) }, Event::Submitted(2), Ok((flipping(shown(Some(1), None), video(2), None), vec![Commit(video(2))]))),
            (Steady { on_screen: shown(Some(1), None) }, Event::KeysChanged, Ok((flipping(shown(Some(1), None), KEYS, None), vec![Commit(KEYS)]))),
            (Scanout::BLANK, Event::EffectsSubmitted(5), Ok((flipping(none, effects(Show(5)), None), vec![Commit(effects(Show(5)))]))),
            (Steady { on_screen: shown(None, Some(5)) }, Event::EffectsOff, Ok((flipping(shown(None, Some(5)), effects(Off), None), vec![Commit(effects(Off))]))),
            (Scanout::BLANK, Event::EffectsOff, Ok((Scanout::BLANK, vec![]))),
            (flipping(none, video(1), None), Event::EffectsOff, Ok((flipping(none, video(1), Some(effects(Off))), vec![]))),
            (flipping(none, video(1), Some(effects(Off))), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![Presented(1)]))),
            (
                flipping(none, video(1), Some(Update { background: Some(2), effects: Some(Off), keys: false })),
                Event::FlipDone,
                Ok((flipping(shown(Some(1), None), video(2), None), vec![Presented(1), Commit(video(2))])),
            ),
            (
                flipping(shown(Some(1), Some(5)), effects(Show(6)), Some(effects(Off))),
                Event::FlipDone,
                Ok((flipping(shown(Some(1), Some(6)), effects(Off), None), vec![Presented(6), Release(5), Commit(effects(Off))])),
            ),
            (Scanout::BLANK, Event::FlipDone, Err(FlipWithoutCommit)),
            (Steady { on_screen: shown(Some(1), Some(5)) }, Event::FlipDone, Err(FlipWithoutCommit)),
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
            (flipping(none, video(1), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![Presented(1)]))),
            (flipping(shown(Some(1), None), video(2), None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(2), None) }, vec![Presented(2), Release(1)]))),
            (
                flipping(shown(Some(1), None), video(2), Some(video(3))),
                Event::FlipDone,
                Ok((flipping(shown(Some(2), None), video(3), None), vec![Presented(2), Release(1), Commit(video(3))])),
            ),
            (flipping(shown(Some(1), None), KEYS, None), Event::FlipDone, Ok((Steady { on_screen: shown(Some(1), None) }, vec![KeysFlipped]))),
            (
                flipping(shown(Some(1), None), both(2), Some(KEYS)),
                Event::FlipDone,
                Ok((flipping(shown(Some(2), None), KEYS, None), vec![Presented(2), Release(1), KeysFlipped, Commit(KEYS)])),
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
    fn what_waits_for_a_flip_is_the_only_commit_after_it_less_what_the_flip_did() {
        let updates = [video(2), KEYS, effects(Show(3)), effects(Off)];
        for incoming in updates {
            for queued in [None].into_iter().chain(updates.map(Some)) {
                let state = flipping(shown(Some(1), Some(9)), incoming, queued);
                for event in [Event::Submitted(4), Event::EffectsSubmitted(5), Event::EffectsOff, Event::KeysChanged] {
                    let (changed, effects) = step(state, event).unwrap();
                    assert!(!effects.iter().any(|effect| matches!(effect, Commit(_))), "{state:?} already has a commit in flight: {effects:?}");
                    let Flipping { queued: Some(waiting), .. } = changed else { panic!("{event:?} waits behind {state:?}") };
                    let already_off = incoming.effects == Some(Off) && waiting.effects == Some(Off);
                    let expected = if already_off { Update { effects: None, ..waiting } } else { waiting };
                    let (_, effects) = step(changed, Event::FlipDone).unwrap();
                    let commits: Vec<Update> = effects.iter().filter_map(|effect| if let Commit(update) = effect { Some(*update) } else { None }).collect();
                    let wanted = if expected == Update::NOTHING { vec![] } else { vec![expected] };
                    assert_eq!(commits, wanted, "{state:?} then {event:?}");
                }
            }
        }
    }

    #[test]
    fn vblanks_come_at_the_mode_s_pixel_clock() {
        assert_eq!(vblank_every(148_500, 2200, 1125), Some(Duration::from_nanos(16_666_666)));
        assert_eq!(vblank_every(0, 2200, 1125), None);
    }
}
