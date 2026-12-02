//! Which key the key scanner means when it reports what's down: the stock firmware sends the HID usages
//! the keyboard sends the PC, not which physical keys are down, so each usage is found in the keymap.

use std::collections::HashMap;

use crate::keymap::{KeyAction, Keymap};

/// What a key sends the PC, as the key scanner reports it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Usage {
    /// A keyboard-page usage
    Key(u8),
    /// A bit of the modifier byte: bit 0 is Left Ctrl, bit 7 Right GUI
    Modifier(u8),
}

/// The usage a QMK key code sends, if it's a plain key or a modifier. Layer keys, macros, media keys
/// and `KC_NO` send none the key scanner reports.
pub fn usage(code: &str) -> Option<Usage> {
    let name = code.strip_prefix("KC_").unwrap_or(code);
    if let [letter @ b'A'..=b'Z'] = name.as_bytes() {
        return Some(Usage::Key(0x04 + letter - b'A'));
    }
    if let [digit @ b'1'..=b'9'] = name.as_bytes() {
        return Some(Usage::Key(0x1e + digit - b'1'));
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        return match n {
            1..=12 => Some(Usage::Key(0x3a + n - 1)),
            13..=24 => Some(Usage::Key(0x68 + n - 13)),
            _ => None,
        };
    }
    let key = match name {
        "0" => 0x27,
        "ENTER" => 0x28,
        "ESCAPE" => 0x29,
        "BACKSPACE" => 0x2a,
        "TAB" => 0x2b,
        "SPACE" => 0x2c,
        "MINUS" => 0x2d,
        "EQUAL" => 0x2e,
        "LEFT_BRACKET" => 0x2f,
        "RIGHT_BRACKET" => 0x30,
        "BACKSLASH" => 0x31,
        "NONUS_HASH" => 0x32,
        "SEMICOLON" => 0x33,
        "QUOTE" => 0x34,
        "GRAVE" => 0x35,
        "COMMA" => 0x36,
        "DOT" => 0x37,
        "SLASH" => 0x38,
        "CAPS_LOCK" => 0x39,
        "PRINT_SCREEN" => 0x46,
        "SCROLL_LOCK" => 0x47,
        "PAUSE" => 0x48,
        "INSERT" => 0x49,
        "HOME" => 0x4a,
        "PAGE_UP" => 0x4b,
        "DELETE" => 0x4c,
        "END" => 0x4d,
        "PAGE_DOWN" => 0x4e,
        "RIGHT" => 0x4f,
        "LEFT" => 0x50,
        "DOWN" => 0x51,
        "UP" => 0x52,
        "NUM_LOCK" => 0x53,
        "NONUS_BACKSLASH" => 0x64,
        "APPLICATION" => 0x65,
        _ => {
            let bit = match name {
                "LEFT_CTRL" => 0,
                "LEFT_SHIFT" => 1,
                "LEFT_ALT" => 2,
                "LEFT_GUI" => 3,
                "RIGHT_CTRL" => 4,
                "RIGHT_SHIFT" => 5,
                "RIGHT_ALT" => 6,
                "RIGHT_GUI" => 7,
                _ => return None,
            };
            return Some(Usage::Modifier(bit));
        }
    };
    Some(Usage::Key(key))
}

/// The keys that send each usage on a keymap's base layer. Usually one, but ISO's tall Enter is two
/// keys of the layout, and the key scanner's report can't tell keys with the same code apart.
pub struct KeysByUsage(HashMap<Usage, Vec<usize>>);

impl KeysByUsage {
    pub fn new(keymap: &Keymap) -> Self {
        let mut keys: HashMap<Usage, Vec<usize>> = HashMap::new();
        for (key, action) in keymap.base().iter().enumerate() {
            if let KeyAction::Key { code, .. } = action
                && let Some(usage) = usage(code)
            {
                keys.entry(usage).or_default().push(key);
            }
        }
        Self(keys)
    }

    pub fn keys(&self, usage: Usage) -> &[usize] {
        self.0.get(&usage).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layout, Variant};

    #[test]
    fn codes_send_the_usages_the_hid_tables_give() {
        for (code, expected) in [
            ("KC_A", Usage::Key(0x04)),
            ("KC_Z", Usage::Key(0x1d)),
            ("KC_1", Usage::Key(0x1e)),
            ("KC_9", Usage::Key(0x26)),
            ("KC_0", Usage::Key(0x27)),
            ("KC_SPACE", Usage::Key(0x2c)),
            ("KC_F1", Usage::Key(0x3a)),
            ("KC_F12", Usage::Key(0x45)),
            ("KC_F13", Usage::Key(0x68)),
            ("KC_UP", Usage::Key(0x52)),
            ("KC_LEFT_SHIFT", Usage::Modifier(1)),
            ("KC_RIGHT_GUI", Usage::Modifier(7)),
        ] {
            assert_eq!(usage(code), Some(expected), "{code}");
        }
        for code in ["KC_NO", "KC_TRANSPARENT", "KC_F25", "KC_MEDIA_PLAY_PAUSE"] {
            assert_eq!(usage(code), None, "{code}");
        }
    }

    #[test]
    fn every_default_key_but_fn_is_found_by_what_it_sends() {
        for variant in [Variant::Ansi, Variant::Iso] {
            let keymap = Keymap::default_for(variant);
            let keys = KeysByUsage::new(&keymap);
            let found: Vec<usize> = keys.0.values().flatten().copied().collect();
            let missing: Vec<String> = (0..keymap.keys()).filter(|key| !found.contains(key)).map(|key| keymap.label(0, key)).collect();
            assert_eq!(missing, ["Fn", "Fn"], "{variant:?}");
            assert_eq!(keymap.keys(), Layout::new(variant).keys.len(), "{variant:?}");
        }
    }

    #[test]
    fn left_and_right_modifiers_are_different_keys() {
        let keys = KeysByUsage::new(&Keymap::default_for(Variant::Ansi));
        let (left, right) = (keys.keys(Usage::Modifier(1)), keys.keys(Usage::Modifier(5)));
        assert!(left.len() == 1 && right.len() == 1 && left != right);
        let j: Vec<String> = keys.keys(Usage::Key(0x0d)).iter().map(|&key| Keymap::default_for(Variant::Ansi).label(0, key)).collect();
        assert_eq!(j, ["J"]);
    }

    #[test]
    fn iso_enter_is_both_of_its_keys() {
        let keys = KeysByUsage::new(&Keymap::default_for(Variant::Iso));
        assert_eq!(keys.keys(Usage::Key(0x28)), [44, 59]);
    }
}
