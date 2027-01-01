//! Module resources: files a script asks for by kind and name, never by path. A name resolves only
//! inside its own module's `assets/<kind>/`, so a script can't reach anything else.

use std::fmt;

use std::collections::BTreeMap;

use serde::Serialize;
use specta::Type;

use crate::ASSETS_FOLDER;
use crate::sprite::SpriteFile;

/// Which side a resource ships to; the kind picks its folder under `assets/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    /// Deployed with the module; usable on both sides.
    Keyboard,
    /// Stays on the host.
    Host,
}

impl ResourceKind {
    pub const ALL: [ResourceKind; 2] = [ResourceKind::Keyboard, ResourceKind::Host];

    /// The folder under `assets/`, which is also the Luau table that hands these resources out.
    pub const fn folder(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Host => "host",
        }
    }

    /// What its resources' entry names start with, such as `assets/keyboard/`.
    pub fn entry_prefix(self) -> String {
        format!("{ASSETS_FOLDER}/{}/", self.folder())
    }
}

/// What is wrong with a resource's name or place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResourceProblem {
    Name { name: String },
    /// `assets/` has something besides its `keyboard` and `host` folders
    NotInAHalf { name: String },
    /// Two paths have the same key in `script.resources`
    SameKey { first: String, second: String, key: String },
    /// The package doesn't have the resource a script names
    Missing { name: String },
}

impl fmt::Display for ResourceProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name { name } => write!(f, "{name:?} isn't a valid resource name. Use a to z, 0 to 9, '.', '_' and '-', with / between folders, for example icons/sun.svg"),
            Self::NotInAHalf { name } => write!(f, "{ASSETS_FOLDER}/{name} is in the wrong folder. Move it into {ASSETS_FOLDER}/keyboard/ or {ASSETS_FOLDER}/host/"),
            Self::SameKey { first, second, key } => write!(f, "{first} and {second} both become script.resources.{key}. Rename one of them"),
            Self::Missing { name } => write!(f, "the package has no resource {name}"),
        }
    }
}

impl std::error::Error for ResourceProblem {}

/// A checked resource name: `/`-separated segments of `a-z 0-9 . _ -`, none empty, `.` or `..`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceName(String);

impl ResourceName {
    pub fn parse(name: &str) -> Result<Self, ResourceProblem> {
        let plain_segment = |s: &str| {
            !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        };
        if name.split('/').all(plain_segment) { Ok(Self(name.to_owned())) } else { Err(ResourceProblem::Name { name: name.to_owned() }) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A file in a module, as a script names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Resource {
    pub kind: ResourceKind,
    pub name: ResourceName,
}

impl Resource {
    /// Where it sits in the package.
    pub fn entry(&self) -> String {
        self.kind.entry_prefix() + self.name.as_str()
    }

    /// The resource an entry name is, if it's one.
    pub fn of_entry(entry: &str) -> Option<Self> {
        ResourceKind::ALL.into_iter().find_map(|kind| {
            let name = ResourceName::parse(entry.strip_prefix(&kind.entry_prefix())?).ok()?;
            Some(Self { kind, name })
        })
    }
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.entry())
    }
}

/// Luau's reserved words, which can't follow a `.`.
const LUAU_KEYWORDS: [&str; 21] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then",
    "true", "until", "while",
];

/// A path segment's key in `script.resources`: a file loses its extension, `-` and `.` become `_`, and a
/// key that would start with a digit or be a reserved word gets a `_` so it can follow a `.`.
pub fn resource_key(segment: &str, is_file: bool) -> String {
    let stem = match segment.rsplit_once('.') {
        Some((stem, _)) if is_file && !stem.is_empty() => stem,
        _ => segment,
    };
    let mut key: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if key.starts_with(|c: char| c.is_ascii_digit()) {
        key.insert(0, '_');
    }
    if LUAU_KEYWORDS.contains(&key.as_str()) {
        key.push('_');
    }
    key
}

/// The key path a file is under in `script.resources`, such as `icons.partly_cloudy`. A sprite's parts
/// are under their sprite's.
pub fn path_key(name: &str) -> String {
    let (shown, is_sprite) = match SpriteFile::of(name) {
        Some(SpriteFile::Sheet { stem } | SpriteFile::Part { stem, .. }) => (stem, true),
        None => (name, false),
    };
    let segments: Vec<&str> = shown.split('/').collect();
    segments.iter().enumerate().map(|(i, s)| resource_key(s, i + 1 == segments.len() && !is_sprite)).collect::<Vec<_>>().join(".")
}

/// One half's resources as `script.resources` holds them: folders are tables and files are handles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceTree {
    entries: BTreeMap<String, TreeEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeEntry {
    File(ResourceName),
    Folder(ResourceTree),
}

impl ResourceTree {
    /// Fails when two paths would have the same key, like `rain.svg` and `rain.png` side by side.
    pub fn of<'a>(names: impl IntoIterator<Item = &'a ResourceName>) -> Result<Self, ResourceProblem> {
        let mut tree = Self::default();
        let mut claimed: BTreeMap<String, String> = BTreeMap::new();
        for name in names {
            let sprite = SpriteFile::of(name.as_str());
            if let Some(SpriteFile::Part { .. }) = sprite {
                continue;
            }
            let shown = match sprite {
                Some(SpriteFile::Sheet { stem }) => stem,
                _ => name.as_str(),
            };
            let segments: Vec<&str> = shown.split('/').collect();
            let mut folder = &mut tree;
            let mut key_path = String::new();
            for (i, segment) in segments.iter().enumerate() {
                let is_file = i + 1 == segments.len();
                let key = resource_key(segment, is_file && sprite.is_none());
                key_path = if key_path.is_empty() { key.clone() } else { format!("{key_path}.{key}") };
                let path = segments[..=i].join("/");
                let owner = claimed.entry(key_path.clone()).or_insert_with(|| path.clone());
                if *owner != path {
                    return Err(ResourceProblem::SameKey { first: owner.clone(), second: path, key: key_path });
                }
                if is_file {
                    folder.entries.insert(key, TreeEntry::File(name.clone()));
                } else {
                    let entry = folder.entries.entry(key).or_insert_with(|| TreeEntry::Folder(Self::default()));
                    let TreeEntry::Folder(inner) = entry else {
                        return Err(ResourceProblem::SameKey { first: path.clone(), second: path, key: key_path });
                    };
                    folder = inner;
                }
            }
        }
        Ok(tree)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &TreeEntry)> {
        self.entries.iter().map(|(key, entry)| (key.as_str(), entry))
    }

    /// `export type <name> = { ... }`, for the generated `resources.d.luau`. `note` adds to a file's
    /// comment, such as a sprite's frames and length.
    pub fn definition(&self, name: &str, note: &dyn Fn(&ResourceName) -> Option<String>) -> String {
        let mut text = format!("export type {name} = ");
        self.write_type(&mut text, 0, note);
        text.push('\n');
        text
    }

    fn write_type(&self, text: &mut String, depth: usize, note: &dyn Fn(&ResourceName) -> Option<String>) {
        if self.entries.is_empty() {
            text.push_str("{}");
            return;
        }
        text.push_str("{\n");
        for (key, entry) in &self.entries {
            text.push_str(&"    ".repeat(depth + 1));
            text.push_str(key);
            text.push_str(": ");
            match entry {
                TreeEntry::File(name) => {
                    let kind = if matches!(SpriteFile::of(name.as_str()), Some(SpriteFile::Sheet { .. })) { "SpriteResource" } else { "Resource" };
                    text.push_str(&format!("{kind}, -- {}", name.as_str()));
                    if let Some(note) = note(name) {
                        text.push_str(&format!(": {note}"));
                    }
                }
                TreeEntry::Folder(inner) => {
                    inner.write_type(text, depth + 1, note);
                    text.push(',');
                }
            }
            text.push('\n');
        }
        text.push_str(&"    ".repeat(depth));
        text.push('}');
    }
}

/// The types of a widget's files: each half's tree as `KeyboardResources` and `HostResources`.
pub fn resource_definitions(keyboard: &ResourceTree, host: &ResourceTree, note: &dyn Fn(&Resource) -> Option<String>) -> String {
    let in_half = |kind: ResourceKind| move |name: &ResourceName| note(&Resource { kind, name: name.clone() });
    format!("{}{}", keyboard.definition("KeyboardResources", &in_half(ResourceKind::Keyboard)), host.definition("HostResources", &in_half(ResourceKind::Host)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_module() {
        for good in ["bar.svg", "pet/idle-1.png", "a_b/c.d/e.json"] {
            assert!(ResourceName::parse(good).is_ok(), "{good}");
        }
        for bad in ["", "/bar.svg", "pet//idle.png", "../x.png", "pet/../x.png", "./x.png", "Bar.svg", "a b.png", "c:x.png", "a\\b.png"] {
            assert!(ResourceName::parse(bad).is_err(), "{bad:?}");
        }
    }

    fn names(paths: &[&str]) -> Vec<ResourceName> {
        paths.iter().map(|p| ResourceName::parse(p).unwrap()).collect()
    }

    #[test]
    fn keys_are_names_luau_can_follow_a_dot_with() {
        assert_eq!(resource_key("rain.svg", true), "rain");
        assert_eq!(resource_key("partly-cloudy.svg", true), "partly_cloudy");
        assert_eq!(resource_key("inter-bold.v2.ttf", true), "inter_bold_v2");
        assert_eq!(resource_key("2x.png", true), "_2x");
        assert_eq!(resource_key("end.svg", true), "end_");
        assert_eq!(resource_key(".hidden", true), "_hidden");
        assert_eq!(resource_key("night.v2", false), "night_v2");
    }

    #[test]
    fn folders_nest_and_files_keep_their_paths() {
        let tree = ResourceTree::of(&names(&["icons/night/rain.svg", "icons/clear.svg", "codes.json"])).unwrap();
        assert_eq!(
            tree.definition("T", &|_| None),
            "export type T = {\n    codes: Resource, -- codes.json\n    icons: {\n        clear: Resource, -- icons/clear.svg\n        night: {\n            rain: Resource, -- icons/night/rain.svg\n        },\n    },\n}\n"
        );
        assert_eq!(ResourceTree::of(&[]).unwrap().definition("T", &|_| None), "export type T = {}\n");
    }

    #[test]
    fn a_sprite_is_one_key_and_its_parts_have_none() {
        let tree = ResourceTree::of(&names(&["pets/run.sprite.json", "pets/run.sprite.1.png", "pets/run.sprite.2.png"])).unwrap();
        let note = |name: &ResourceName| (name.as_str() == "pets/run.sprite.json").then(|| "18 frames".to_owned());
        assert_eq!(tree.definition("T", &note), "export type T = {\n    pets: {\n        run: SpriteResource, -- pets/run.sprite.json: 18 frames\n    },\n}\n");
        let error = ResourceTree::of(&names(&["run.png", "run.sprite.json"])).unwrap_err().to_string();
        assert!(error.contains("Rename one"), "{error}");
    }

    #[test]
    fn a_path_has_the_key_its_tree_gives() {
        assert_eq!(path_key("icons/partly-cloudy.svg"), "icons.partly_cloudy");
        assert_eq!(path_key("pets/run.sprite.json"), "pets.run");
        assert_eq!(path_key("pets/run.sprite.2.png"), "pets.run");
    }

    #[test]
    fn paths_with_one_key_are_refused() {
        for clash in [&["icons/rain.svg", "icons/rain.png"][..], &["icons.svg", "icons/a.svg"], &["icons/a.svg", "icons.svg"], &["a-b.svg", "a_b.svg"]] {
            let error = ResourceTree::of(&names(clash)).unwrap_err().to_string();
            assert!(error.contains("Rename one"), "{clash:?}: {error}");
        }
    }
}
