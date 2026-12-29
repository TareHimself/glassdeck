//! Which keys go down and up, and when.

use std::collections::BTreeSet;
use std::time::Duration;

use glassdeck_key_layers::FwLayer;
use glassdeck_layout::keymap::{KeyAction, Keymap};

/// One key held for a while. `key` is its place on the keyboard, or in a key set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub key: usize,
    pub down_at: Duration,
    /// None while it's still held
    pub up_at: Option<Duration>,
}

impl Press {
    pub fn overlaps(&self, other: &Press) -> bool {
        let starts_before_end = |a: &Press, b: &Press| b.up_at.is_none_or(|up| a.down_at < up);
        self.key == other.key && starts_before_end(self, other) && starts_before_end(other, self)
    }
}

/// A key goes down or comes up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    pub at: Duration,
    pub key: usize,
    pub down: bool,
}

/// In the order they happen; at the same moment, keys come up before others go down.
pub fn changes(presses: &[Press]) -> Vec<KeyChange> {
    let downs = presses.iter().map(|press| KeyChange { at: press.down_at, key: press.key, down: true });
    let ups = presses.iter().filter_map(|press| press.up_at.map(|at| KeyChange { at, key: press.key, down: false }));
    let mut changes: Vec<KeyChange> = downs.chain(ups).collect();
    changes.sort_by_key(|change| (change.at, change.down));
    changes
}

/// The keys that are down.
#[derive(Clone, Debug, Default)]
pub struct Held(BTreeSet<usize>);

impl Held {
    pub fn follow(&mut self, change: KeyChange) {
        if change.down { self.0.insert(change.key) } else { self.0.remove(&change.key) };
    }

    /// The keymap's layer that is on, and whether a Shift is down.
    pub fn modifiers(&self, keymap: &Keymap) -> (FwLayer, bool) {
        let actions = || self.0.iter().filter_map(|key| keymap.base().get(*key));
        let fn_held = actions().any(|action| matches!(action, KeyAction::Layer { .. }));
        let shift = actions().any(|action| matches!(action, KeyAction::Key { code, .. } if code == "KC_LEFT_SHIFT" || code == "KC_RIGHT_SHIFT"));
        (if fn_held { FwLayer::Fn } else { FwLayer::Base }, shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: usize, down_at: u64, up_at: Option<u64>) -> Press {
        Press { key, down_at: Duration::from_secs(down_at), up_at: up_at.map(Duration::from_secs) }
    }

    #[test]
    fn keys_change_in_the_order_they_happen() {
        let order: Vec<(u64, usize, bool)> = changes(&[press(1, 2, None), press(2, 0, Some(2)), press(1, 1, Some(2))]).iter().map(|c| (c.at.as_secs(), c.key, c.down)).collect();
        assert_eq!(order, [(0, 2, true), (1, 1, true), (2, 2, false), (2, 1, false), (2, 1, true)]);
    }

    #[test]
    fn a_key_cannot_go_down_while_it_is_down() {
        assert!(press(1, 0, None).overlaps(&press(1, 5, Some(6))));
        assert!(press(1, 0, Some(3)).overlaps(&press(1, 2, None)));
        assert!(!press(1, 0, Some(2)).overlaps(&press(1, 2, None)));
        assert!(!press(1, 0, None).overlaps(&press(2, 0, None)));
    }
}
