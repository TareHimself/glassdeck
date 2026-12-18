//! The key sets Glassdeck ships, which need no package: "Built in" and "Media keys".

use glassdeck_layout::usage::{SendUsage, send_usage};

pub const BUILT_IN_SET: &str = "builtin";
pub const MEDIA_ICONS_SET: &str = "media-icons";
/// An Image key's picture: a PNG, base64 in its `picture` option
pub const PICTURE_OPTION: &str = "picture";
pub const MAX_PICTURE_BYTES: usize = 256 * 1024;
/// A Send key's QMK code, such as `KC_F13`, in its `code` option
pub const CODE_OPTION: &str = "code";

/// Windows locks with Win+L.
const LEFT_GUI: u8 = 0xe3;
const L: u8 = 0x0f;
const BRIGHTNESS_UP: u16 = 0x6f;
const BRIGHTNESS_DOWN: u16 = 0x70;
const SLEEP: u16 = 0x32;
const PLAY_PAUSE: u16 = 0xcd;
const NEXT_TRACK: u16 = 0xb5;
const PREVIOUS_TRACK: u16 = 0xb6;
const MUTE: u16 = 0xe2;
const VOLUME_UP: u16 = 0xe9;
const VOLUME_DOWN: u16 = 0xea;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltInKey {
    /// A picture; the key still does what it did
    Image,
    /// A label and a code to send instead of the key's own
    Send,
    /// Draws nothing and sends nothing
    Blank,
    Lock,
    Dim,
    Bright,
    Sleep,
    Previous,
    Play,
    Next,
    Mute,
    VolumeDown,
    VolumeUp,
}

const ALL: [(&str, &str, BuiltInKey); 13] = [
    (BUILT_IN_SET, "image", BuiltInKey::Image),
    (BUILT_IN_SET, "send", BuiltInKey::Send),
    (BUILT_IN_SET, "blank", BuiltInKey::Blank),
    (BUILT_IN_SET, "lock", BuiltInKey::Lock),
    (BUILT_IN_SET, "dim", BuiltInKey::Dim),
    (BUILT_IN_SET, "bright", BuiltInKey::Bright),
    (BUILT_IN_SET, "sleep", BuiltInKey::Sleep),
    (MEDIA_ICONS_SET, "prev", BuiltInKey::Previous),
    (MEDIA_ICONS_SET, "play", BuiltInKey::Play),
    (MEDIA_ICONS_SET, "next", BuiltInKey::Next),
    (MEDIA_ICONS_SET, "mute", BuiltInKey::Mute),
    (MEDIA_ICONS_SET, "vol-down", BuiltInKey::VolumeDown),
    (MEDIA_ICONS_SET, "vol-up", BuiltInKey::VolumeUp),
];

impl BuiltInKey {
    pub fn find(set: &str, key: &str) -> Option<Self> {
        ALL.iter().find(|(s, k, _)| *s == set && *k == key).map(|(_, _, found)| *found)
    }

    pub fn is_built_in_set(set: &str) -> bool {
        set == BUILT_IN_SET || set == MEDIA_ICONS_SET
    }

    /// An Image key's PNG, from its options.
    pub fn picture(options: &crate::Options) -> Result<Vec<u8>, String> {
        use base64::Engine;
        let text = options.get(PICTURE_OPTION).and_then(|v| v.as_str()).ok_or("an Image key needs a picture")?;
        let png = base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| format!("an Image key's picture isn't base64: {e}"))?;
        if png.len() > MAX_PICTURE_BYTES {
            return Err(format!("an Image key's picture is {} KiB; at most {} KiB fit", png.len() / 1024, MAX_PICTURE_BYTES / 1024));
        }
        Ok(png)
    }

    /// What the key holds down on the PC while it's pressed, in the order it presses them. Nothing for
    /// Image, which only changes a key's look, and for Blank.
    pub fn sends(self, options: &crate::Options) -> Result<Vec<SendUsage>, String> {
        Ok(match self {
            Self::Send => {
                let code = options.get(CODE_OPTION).and_then(|v| v.as_str()).ok_or("a Send key needs a code")?;
                vec![send_usage(code).ok_or_else(|| format!("a Send key's code {code} isn't one the keyboard can send"))?]
            }
            Self::Lock => vec![SendUsage::Key(LEFT_GUI), SendUsage::Key(L)],
            Self::Dim => vec![SendUsage::Consumer(BRIGHTNESS_DOWN)],
            Self::Bright => vec![SendUsage::Consumer(BRIGHTNESS_UP)],
            Self::Sleep => vec![SendUsage::Consumer(SLEEP)],
            Self::Previous => vec![SendUsage::Consumer(PREVIOUS_TRACK)],
            Self::Play => vec![SendUsage::Consumer(PLAY_PAUSE)],
            Self::Next => vec![SendUsage::Consumer(NEXT_TRACK)],
            Self::Mute => vec![SendUsage::Consumer(MUTE)],
            Self::VolumeDown => vec![SendUsage::Consumer(VOLUME_DOWN)],
            Self::VolumeUp => vec![SendUsage::Consumer(VOLUME_UP)],
            Self::Image | Self::Blank => Vec::new(),
        })
    }

    /// Image only changes a key's look; the rest replace what it sends.
    pub fn prevents_default(self) -> bool {
        self != Self::Image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_only_in_their_own_set() {
        assert_eq!(BuiltInKey::find(MEDIA_ICONS_SET, "play"), Some(BuiltInKey::Play));
        assert_eq!(BuiltInKey::find(BUILT_IN_SET, "play"), None);
        assert_eq!(BuiltInKey::find("widget.local.user.spotify", "play"), None);
    }

    #[test]
    fn every_key_but_image_prevents() {
        let keeps: Vec<&str> = ALL.iter().filter(|(_, _, key)| !key.prevents_default()).map(|(_, id, _)| *id).collect();
        assert_eq!(keeps, ["image"]);
    }

    #[test]
    fn keys_that_prevent_send_something_instead_except_blank() {
        let none = crate::Options::new();
        for (_, id, key) in ALL.iter().filter(|(_, _, key)| key.prevents_default() && !matches!(key, BuiltInKey::Send | BuiltInKey::Blank)) {
            assert!(!key.sends(&none).unwrap().is_empty(), "{id}");
        }
        assert_eq!(BuiltInKey::Blank.sends(&none), Ok(Vec::new()));
        let code = |code: &str| serde_json::json!({ CODE_OPTION: code }).as_object().unwrap().clone();
        assert_eq!(BuiltInKey::Send.sends(&code("KC_F13")), Ok(vec![SendUsage::Key(0x68)]));
        assert!(BuiltInKey::Send.sends(&none).unwrap_err().contains("needs a code"));
        assert!(BuiltInKey::Send.sends(&code("KC_FN")).unwrap_err().contains("isn't one"));
    }
}
