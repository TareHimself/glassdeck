//! Which keys go down and up, from each report the key scanner sends. Nothing here keeps or logs what
//! was typed.

use std::collections::BTreeSet;

use glassdeck_layout::usage::{KeysByUsage, Usage};
use glassdeck_scanner_proto::flux::FluxKeyState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    /// In the layout's key order
    pub key: usize,
    pub down: bool,
}

/// The keys down in `state`. Keys that send no usage, such as Fn, are never among them.
pub fn keys_down(state: &FluxKeyState, keys: &KeysByUsage) -> BTreeSet<usize> {
    let usages = (0..=u8::MAX).filter(|&usage| state.is_down(usage)).map(Usage::Key);
    let modifiers = (0..8).filter(|bit| state.modifiers & (1 << bit) != 0).map(Usage::Modifier);
    usages.chain(modifiers).flat_map(|usage| keys.keys(usage).iter().copied()).collect()
}

/// What changed from `before` to `now`: the keys that went up, then the ones that went down.
pub fn changes(before: &BTreeSet<usize>, now: &BTreeSet<usize>) -> Vec<KeyChange> {
    let up = before.difference(now).map(|&key| KeyChange { key, down: false });
    let down = now.difference(before).map(|&key| KeyChange { key, down: true });
    up.chain(down).collect()
}

#[cfg(test)]
mod tests {
    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::Keymap;

    use super::*;

    fn state(usages: &[u8], modifiers: u8) -> FluxKeyState {
        let mut bits = [0u8; 28];
        for &usage in usages {
            bits[usage as usize / 8] |= 1 << (usage % 8);
        }
        FluxKeyState { sequence: 0, usages: bits, modifiers }
    }

    #[test]
    fn usages_and_modifiers_become_keys() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let keys = KeysByUsage::new(&keymap);
        let down = keys_down(&state(&[0x0d, 0x2c], 0x20), &keys);
        let labels: Vec<String> = down.iter().map(|&key| keymap.label(0, key)).collect();
        assert_eq!(labels.len(), 3);
        for label in ["J", "Space", "Shift"] {
            assert!(labels.contains(&label.to_owned()), "{labels:?}");
        }
        assert!(keys_down(&state(&[0x01], 0), &keys).is_empty(), "too many keys at once is a usage too, but no key's");
    }

    #[test]
    fn only_what_changed_is_reported() {
        let before: BTreeSet<usize> = [3, 7].into();
        let now: BTreeSet<usize> = [7, 9].into();
        assert_eq!(changes(&before, &now), [KeyChange { key: 3, down: false }, KeyChange { key: 9, down: true }]);
        assert_eq!(changes(&now, &now), []);
    }
}
