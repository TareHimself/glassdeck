use std::borrow::Borrow;
use std::fmt;
use std::hash::{Hash, Hasher};

use crate::{BRIDGE_SCRIPT, CANVAS_SOURCE, EFFECT_SOURCE, HOST_SCRIPT, KEYBOARD_SCRIPT, MANIFEST, OPTIONS_SCRIPT, Resource};

/// The scripts a package can hold, each in its own file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptFile {
    Keyboard,
    Host,
    Options,
    Bridge,
}

impl ScriptFile {
    pub const ALL: [ScriptFile; 4] = [Self::Keyboard, Self::Host, Self::Options, Self::Bridge];

    /// Its file name in a package and its source folder.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keyboard => KEYBOARD_SCRIPT,
            Self::Host => HOST_SCRIPT,
            Self::Options => OPTIONS_SCRIPT,
            Self::Bridge => BRIDGE_SCRIPT,
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|script| script.name() == name)
    }
}

/// What a package's entry is, told by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EntryKind {
    Manifest,
    Script(ScriptFile),
    Resource(Resource),
    /// A canvas's or shader effect's Slang source, written for an API version like a script
    ShaderSource,
    /// Anything else, such as a background's video or a board's compiled code
    Other,
}

/// An entry's name, with what it is. Equal and hashed as its name, so a map keyed on it is looked up by `&str`.
#[derive(Clone, Debug)]
pub(crate) struct EntryName {
    text: String,
    kind: EntryKind,
}

impl EntryName {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let kind = if text == MANIFEST {
            EntryKind::Manifest
        } else if let Some(script) = ScriptFile::named(&text) {
            EntryKind::Script(script)
        } else if let Some(resource) = Resource::of_entry(&text) {
            EntryKind::Resource(resource)
        } else if text == CANVAS_SOURCE || text == EFFECT_SOURCE {
            EntryKind::ShaderSource
        } else {
            EntryKind::Other
        };
        Self { text, kind }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) fn kind(&self) -> &EntryKind {
        &self.kind
    }

    /// Whether it's written for an API version. A board's canvas is already compiled, so only its script is.
    pub(crate) fn uses_api(&self) -> bool {
        matches!(self.kind, EntryKind::Script(_) | EntryKind::ShaderSource)
    }
}

impl PartialEq for EntryName {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for EntryName {}

impl Hash for EntryName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.as_str().hash(state);
    }
}

impl Borrow<str> for EntryName {
    fn borrow(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for EntryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ResourceKind, ResourceName};

    #[test]
    fn a_name_says_what_the_entry_is() {
        assert_eq!(*EntryName::new(MANIFEST).kind(), EntryKind::Manifest);
        assert_eq!(*EntryName::new("bridge.luau").kind(), EntryKind::Script(ScriptFile::Bridge));
        let resource = Resource { kind: ResourceKind::Host, name: ResourceName::parse("icons/sun.png").unwrap() };
        assert_eq!(*EntryName::new("assets/host/icons/sun.png").kind(), EntryKind::Resource(resource));
        assert_eq!(*EntryName::new("assets/host/Sun.png").kind(), EntryKind::Other, "not a resource name");
        assert_eq!(*EntryName::new("assets/other/sun.png").kind(), EntryKind::Other);
        assert_eq!(*EntryName::new(CANVAS_SOURCE).kind(), EntryKind::ShaderSource);
        assert_eq!(*EntryName::new("murrine/info.json").kind(), EntryKind::Other);
    }

    #[test]
    fn a_map_keyed_on_names_is_looked_up_by_text() {
        let map = std::collections::HashMap::from([(EntryName::new("keyboard.luau"), 1)]);
        assert_eq!(map.get("keyboard.luau"), Some(&1));
        assert_eq!(map.get("host.luau"), None);
    }
}
