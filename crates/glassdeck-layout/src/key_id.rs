//! The names keys go by in layer files, scripts and the AI tools. An id always means the same physical
//! key, whatever the keymap, Fn or Shift make it send.

use std::fmt;

use crate::Variant;
use crate::usage::{SendUsage, send_usage};

/// A key by its id: one of the keyboard's, or one that can only be sent, such as `PlayPause`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId(usize);

/// Every id with the QMK code of what it sends. The keyboard handles Fn itself, so that sends nothing.
const KEYS: &[(&str, Option<&str>)] = &[
    ("Escape", Some("KC_ESCAPE")),
    ("F1", Some("KC_F1")),
    ("F2", Some("KC_F2")),
    ("F3", Some("KC_F3")),
    ("F4", Some("KC_F4")),
    ("F5", Some("KC_F5")),
    ("F6", Some("KC_F6")),
    ("F7", Some("KC_F7")),
    ("F8", Some("KC_F8")),
    ("F9", Some("KC_F9")),
    ("F10", Some("KC_F10")),
    ("F11", Some("KC_F11")),
    ("F12", Some("KC_F12")),
    ("PrintScreen", Some("KC_PRINT_SCREEN")),
    ("Insert", Some("KC_INSERT")),
    ("Pause", Some("KC_PAUSE")),
    ("Delete", Some("KC_DELETE")),
    ("Grave", Some("KC_GRAVE")),
    ("Digit1", Some("KC_1")),
    ("Digit2", Some("KC_2")),
    ("Digit3", Some("KC_3")),
    ("Digit4", Some("KC_4")),
    ("Digit5", Some("KC_5")),
    ("Digit6", Some("KC_6")),
    ("Digit7", Some("KC_7")),
    ("Digit8", Some("KC_8")),
    ("Digit9", Some("KC_9")),
    ("Digit0", Some("KC_0")),
    ("Minus", Some("KC_MINUS")),
    ("Equal", Some("KC_EQUAL")),
    ("Backspace", Some("KC_BACKSPACE")),
    ("Home", Some("KC_HOME")),
    ("Tab", Some("KC_TAB")),
    ("LeftBracket", Some("KC_LEFT_BRACKET")),
    ("RightBracket", Some("KC_RIGHT_BRACKET")),
    ("Backslash", Some("KC_BACKSLASH")),
    ("IsoBackslash", Some("KC_NONUS_BACKSLASH")),
    ("End", Some("KC_END")),
    ("CapsLock", Some("KC_CAPS_LOCK")),
    ("Semicolon", Some("KC_SEMICOLON")),
    ("Quote", Some("KC_QUOTE")),
    ("Enter", Some("KC_ENTER")),
    ("PageUp", Some("KC_PAGE_UP")),
    ("LeftShift", Some("KC_LEFT_SHIFT")),
    ("Comma", Some("KC_COMMA")),
    ("Dot", Some("KC_DOT")),
    ("Slash", Some("KC_SLASH")),
    ("RightShift", Some("KC_RIGHT_SHIFT")),
    ("Up", Some("KC_UP")),
    ("PageDown", Some("KC_PAGE_DOWN")),
    ("LeftCtrl", Some("KC_LEFT_CTRL")),
    ("LeftFn", None),
    ("LeftWin", Some("KC_LEFT_GUI")),
    ("LeftAlt", Some("KC_LEFT_ALT")),
    ("Space", Some("KC_SPACE")),
    ("RightAlt", Some("KC_RIGHT_ALT")),
    ("RightFn", None),
    ("RightCtrl", Some("KC_RIGHT_CTRL")),
    ("Left", Some("KC_LEFT")),
    ("Down", Some("KC_DOWN")),
    ("Right", Some("KC_RIGHT")),
    ("A", Some("KC_A")),
    ("B", Some("KC_B")),
    ("C", Some("KC_C")),
    ("D", Some("KC_D")),
    ("E", Some("KC_E")),
    ("F", Some("KC_F")),
    ("G", Some("KC_G")),
    ("H", Some("KC_H")),
    ("I", Some("KC_I")),
    ("J", Some("KC_J")),
    ("K", Some("KC_K")),
    ("L", Some("KC_L")),
    ("M", Some("KC_M")),
    ("N", Some("KC_N")),
    ("O", Some("KC_O")),
    ("P", Some("KC_P")),
    ("Q", Some("KC_Q")),
    ("R", Some("KC_R")),
    ("S", Some("KC_S")),
    ("T", Some("KC_T")),
    ("U", Some("KC_U")),
    ("V", Some("KC_V")),
    ("W", Some("KC_W")),
    ("X", Some("KC_X")),
    ("Y", Some("KC_Y")),
    ("Z", Some("KC_Z")),
    ("PlayPause", Some("KC_MEDIA_PLAY_PAUSE")),
    ("NextTrack", Some("KC_MEDIA_NEXT_TRACK")),
    ("PreviousTrack", Some("KC_MEDIA_PREV_TRACK")),
    ("Stop", Some("KC_MEDIA_STOP")),
    ("Mute", Some("KC_AUDIO_MUTE")),
    ("VolumeUp", Some("KC_AUDIO_VOL_UP")),
    ("VolumeDown", Some("KC_AUDIO_VOL_DOWN")),
    ("BrightnessUp", Some("KC_BRIGHTNESS_UP")),
    ("BrightnessDown", Some("KC_BRIGHTNESS_DOWN")),
    ("Sleep", Some("KC_SYSTEM_SLEEP")),
    ("F13", Some("KC_F13")),
    ("F14", Some("KC_F14")),
    ("F15", Some("KC_F15")),
    ("F16", Some("KC_F16")),
    ("F17", Some("KC_F17")),
    ("F18", Some("KC_F18")),
    ("F19", Some("KC_F19")),
    ("F20", Some("KC_F20")),
    ("F21", Some("KC_F21")),
    ("F22", Some("KC_F22")),
    ("F23", Some("KC_F23")),
    ("F24", Some("KC_F24")),
    ("RightWin", Some("KC_RIGHT_GUI")),
    ("Menu", Some("KC_APPLICATION")),
    ("NumLock", Some("KC_NUM_LOCK")),
    ("ScrollLock", Some("KC_SCROLL_LOCK")),
    ("NonUsHash", Some("KC_NONUS_HASH")),
];

/// The keys row by row, left to right, in the layout's key order.
const ANSI: [&str; 6] = [
    "Escape F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 PrintScreen Insert Delete",
    "Grave Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Home",
    "Tab Q W E R T Y U I O P LeftBracket RightBracket Backslash End",
    "CapsLock A S D F G H J K L Semicolon Quote Enter PageUp",
    "LeftShift Z X C V B N M Comma Dot Slash RightShift Up PageDown",
    "LeftCtrl LeftFn LeftWin LeftAlt Space RightAlt RightFn RightCtrl Left Down Right",
];

/// The tall Enter is a key in two rows, and is one key by its id.
const ISO: [&str; 6] = [
    "Escape F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 PrintScreen Pause Delete",
    "Grave Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Home",
    "Tab Q W E R T Y U I O P LeftBracket RightBracket Enter End",
    "CapsLock A S D F G H J K L Semicolon Quote Backslash Enter PageUp",
    "LeftShift IsoBackslash Z X C V B N M Comma Dot Slash RightShift Up PageDown",
    "LeftCtrl LeftFn LeftWin LeftAlt Space RightAlt RightFn RightCtrl Left Down Right",
];

fn board(variant: Variant) -> impl Iterator<Item = &'static str> {
    let rows = match variant {
        Variant::Ansi => ANSI,
        Variant::Iso => ISO,
    };
    rows.into_iter().flat_map(str::split_whitespace)
}

impl KeyId {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..KEYS.len()).map(Self)
    }

    pub fn parse(name: &str) -> Result<Self, NotAKeyId> {
        Self::named(name).ok_or_else(|| NotAKeyId { name: name.to_owned(), instead: meant_by(name) })
    }

    fn named(name: &str) -> Option<Self> {
        KEYS.iter().position(|(id, _)| *id == name).map(Self)
    }

    /// The id of the key at `position` in the layout's key order.
    pub fn at(position: usize, variant: Variant) -> Option<Self> {
        board(variant).nth(position).and_then(Self::named)
    }

    /// Where it is in the layout's key order, if that keyboard has it. ISO's Enter is where its label is.
    pub fn position(self, variant: Variant) -> Option<usize> {
        board(variant).position(|id| id == self.as_str())
    }

    pub fn is_on_a_board(self) -> bool {
        [Variant::Ansi, Variant::Iso].into_iter().any(|variant| self.position(variant).is_some())
    }

    pub fn as_str(self) -> &'static str {
        KEYS[self.0].0
    }

    /// What it sends the PC. None for Fn.
    pub fn sends(self) -> Option<SendUsage> {
        KEYS[self.0].1.map(|code| send_usage(code).expect("every code in the list is one the keyboard sends"))
    }
}

/// The keys of a number pad, which the keyboard doesn't have. Other programs name them this way.
const NUMBER_PAD: &str = "Numpad0 Numpad1 Numpad2 Numpad3 Numpad4 Numpad5 Numpad6 Numpad7 Numpad8 Numpad9 \
    NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadDecimal NumpadComma NumpadEnter NumpadEqual";

/// Whether `name` is a key of other keyboards that this one never has.
pub fn is_on_other_keyboards(name: &str) -> bool {
    NUMBER_PAD.split_whitespace().any(|key| key == name)
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The ids to write in place of a QMK code, a position such as `key:7`, or an id in the wrong case.
fn meant_by(name: &str) -> Vec<KeyId> {
    if let Some(position) = name.strip_prefix("key:").and_then(|position| position.parse().ok()) {
        let mut ids: Vec<KeyId> = [Variant::Ansi, Variant::Iso].into_iter().filter_map(|variant| KeyId::at(position, variant)).collect();
        ids.dedup();
        return ids;
    }
    KeyId::all().filter(|key| KEYS[key.0].1 == Some(name) || key.as_str().eq_ignore_ascii_case(name)).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotAKeyId {
    name: String,
    instead: Vec<KeyId>,
}

impl NotAKeyId {
    /// The ids that may be meant: none for a name that is like no other, and ANSI's then ISO's for a
    /// position that isn't the same key on both.
    pub fn instead(&self) -> &[KeyId] {
        &self.instead
    }
}

impl fmt::Display for NotAKeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} isn't a key id", self.name)?;
        match self.instead.as_slice() {
            [] => write!(f, ", such as F7, Digit1 or PageUp"),
            [id] => write!(f, ": write {id}"),
            [ansi, iso, ..] => write!(f, ": write {ansi}, or {iso} on an ISO keyboard"),
        }
    }
}

impl std::error::Error for NotAKeyId {}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::Layout;
    use crate::keymap::{KeyAction, Keymap};

    #[test]
    fn every_key_of_both_boards_has_its_own_id_and_isos_tall_enter_is_one() {
        for (variant, twice) in [(Variant::Ansi, 0), (Variant::Iso, 1)] {
            let keys = Layout::new(variant).keys.len();
            let ids: Vec<KeyId> = (0..keys).map(|key| KeyId::at(key, variant).unwrap()).collect();
            assert_eq!(KeyId::at(keys, variant), None);
            assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), keys - twice, "{variant:?}");
            for (position, id) in ids.iter().enumerate().filter(|(_, id)| id.as_str() != "Enter") {
                assert_eq!(id.position(variant), Some(position), "{id}");
            }
            assert_eq!(ids.iter().filter(|id| id.as_str() == "Enter").count(), 1 + twice);
        }
    }

    #[test]
    fn each_id_is_on_the_key_with_its_code_in_the_keymap_a_keyboard_comes_with() {
        for variant in [Variant::Ansi, Variant::Iso] {
            for (position, action) in Keymap::default_for(variant).base().iter().enumerate() {
                let id = KeyId::at(position, variant).unwrap();
                match action {
                    KeyAction::Key { code, .. } => assert_eq!(KEYS[id.0].1, Some(code.as_str()), "{id}"),
                    _ => assert!(["LeftFn", "RightFn"].contains(&id.as_str())),
                }
            }
        }
    }

    #[test]
    fn every_id_but_fn_sends_something_of_its_own() {
        let sent: Vec<SendUsage> = KeyId::all().filter_map(KeyId::sends).collect();
        assert_eq!(sent.len(), KEYS.len() - 2);
        assert!(sent.iter().enumerate().all(|(n, usage)| !sent[..n].contains(usage)));
    }

    #[test]
    fn an_old_name_says_which_id_to_write() {
        let refused = |name: &str| KeyId::parse(name).unwrap_err().to_string();
        assert_eq!(refused("KC_F7"), "KC_F7 isn't a key id: write F7");
        assert_eq!(refused("key:7"), "key:7 isn't a key id: write F7");
        assert_eq!(refused("key:14"), "key:14 isn't a key id: write Insert, or Pause on an ISO keyboard");
        assert_eq!(refused("pageup"), "pageup isn't a key id: write PageUp");
        assert_eq!(refused("KC_NOPE"), "KC_NOPE isn't a key id, such as F7, Digit1 or PageUp");
        assert_eq!(refused("key:500"), "key:500 isn't a key id, such as F7, Digit1 or PageUp");
    }
}
