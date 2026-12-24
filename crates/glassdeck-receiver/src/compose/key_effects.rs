//! The key effect pictures sent to the screen, and how long they and the key presses in them took to
//! show.

use std::collections::HashMap;

use crate::effect_feed::{EffectTimes, EffectTiming};
use crate::presentation::Outcome;

#[derive(Default)]
pub struct KeyEffectPictures {
    /// Sent to the compositor, by token
    in_flight: HashMap<u64, EffectTiming>,
    times: EffectTimes,
}

impl KeyEffectPictures {
    pub fn sent(&mut self, token: u64, timing: EffectTiming) {
        self.in_flight.insert(token, timing);
    }

    pub fn is_waiting_for(&self, outcome: Outcome) -> bool {
        self.in_flight.contains_key(&outcome.token())
    }

    /// Records what became of a picture. Gives the time of the key press that a dropped one was the
    /// first to show, which the next picture shows instead.
    pub fn landed(&mut self, outcome: Outcome) -> Option<u64> {
        let EffectTiming { pressed_us, handed_us } = self.in_flight.remove(&outcome.token())?;
        match outcome {
            Outcome::Presented { at_us, .. } => {
                self.times.record_frame(at_us.saturating_sub(handed_us));
                if let Some(pressed_us) = pressed_us {
                    self.times.record_press(at_us.saturating_sub(pressed_us));
                }
                None
            }
            Outcome::Dropped { .. } => pressed_us,
        }
    }

    /// A line for the log, if any press was shown; and starts over.
    pub fn take_summary(&mut self) -> Option<String> {
        self.times.take_summary()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shown_press_is_timed_and_a_dropped_one_is_handed_back() {
        let mut effects = KeyEffectPictures::default();
        effects.sent(0, EffectTiming { pressed_us: Some(1_000), handed_us: 5_000 });
        effects.sent(1, EffectTiming { pressed_us: Some(2_000), handed_us: 6_000 });
        assert!(!effects.is_waiting_for(Outcome::Dropped { token: 2 }), "that's a background's");

        assert_eq!(effects.landed(Outcome::Dropped { token: 0 }), Some(1_000));
        assert_eq!(effects.take_summary(), None, "nothing was shown");

        let shown = Outcome::Presented { token: 1, at_us: 12_000 };
        assert_eq!(effects.landed(shown), None);
        assert!(!effects.is_waiting_for(shown));
        let summary = effects.take_summary().unwrap();
        assert!(summary.contains("1 presses shown, key down to screen 10.0 ms on average"), "{summary}");
    }
}
