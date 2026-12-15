//! The key sets Glassdeck ships, which need no package: "Built in" and "Media icons".

pub const BUILT_IN_SET: &str = "builtin";
pub const MEDIA_ICONS_SET: &str = "media-icons";
/// An Image key's picture: a PNG, base64 in its `picture` option
pub const PICTURE_OPTION: &str = "picture";
pub const MAX_PICTURE_BYTES: usize = 256 * 1024;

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

    /// Media icons only change a key's look; the rest replace what it sends.
    pub fn prevents_default(self) -> bool {
        !matches!(self, Self::Image | Self::Previous | Self::Play | Self::Next | Self::Mute | Self::VolumeDown | Self::VolumeUp)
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
    fn as_the_mock_has_it_send_blank_and_the_shortcuts_prevent() {
        let prevents: Vec<&str> = ALL.iter().filter(|(_, _, key)| key.prevents_default()).map(|(_, id, _)| *id).collect();
        assert_eq!(prevents, ["send", "blank", "lock", "dim", "bright", "sleep"]);
    }
}
