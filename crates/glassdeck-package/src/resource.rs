//! Module resources: files a script asks for by kind and name, never by path. A name resolves only
//! inside its own module's `assets/<kind>/`, so a script can't reach anything else.

use std::fmt;

use std::collections::BTreeMap;

use anyhow::{Result, bail, ensure};

use crate::{ASSETS_FOLDER, HOST_SCRIPT, KEYBOARD_SCRIPT};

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
}

/// A checked resource name: `/`-separated segments of `a-z 0-9 . _ -`, none empty, `.` or `..`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceName(String);

impl ResourceName {
    pub fn parse(name: &str) -> Result<Self> {
        let plain_segment = |s: &str| {
            !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        };
        ensure!(
            name.split('/').all(plain_segment),
            "{name:?} isn't a resource name: use lowercase letters, digits, '.', '_' and '-', in folders split by '/'"
        );
        Ok(Self(name.to_owned()))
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
        format!("{ASSETS_FOLDER}/{}/{}", self.kind.folder(), self.name.as_str())
    }
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.entry())
    }
}

/// The calls that name a resource in a script, each with the kind it names: a script's own files are
/// `script.resource`, and `host.luau` also names the keyboard half's as `keyboard.resource`.
fn resource_calls(script: &str) -> &'static [(&'static str, ResourceKind)] {
    match script {
        KEYBOARD_SCRIPT => &[("script.resource(", ResourceKind::Keyboard)],
        HOST_SCRIPT => &[("script.resource(", ResourceKind::Host), ("keyboard.resource(", ResourceKind::Keyboard)],
        _ => &[],
    }
}

/// The resources `script` names as string literals, so packing can check they exist. Names built at
/// run time are checked when the script runs; `script.resources.<path>` is checked by its types.
pub fn literal_resources(script: &str, source: &str) -> Vec<(ResourceKind, String)> {
    let mut found = Vec::new();
    for &(call, kind) in resource_calls(script) {
        let mut rest = source;
        while let Some(at) = rest.find(call) {
            rest = &rest[at + call.len()..];
            let quoted = rest.trim_start();
            let Some(quote) = quoted.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
            if let Some(end) = quoted[1..].find(quote) {
                found.push((kind, quoted[1..1 + end].to_owned()));
            }
        }
    }
    found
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
    pub fn of<'a>(names: impl IntoIterator<Item = &'a ResourceName>) -> Result<Self> {
        let mut tree = Self::default();
        let mut claimed: BTreeMap<String, String> = BTreeMap::new();
        for name in names {
            let segments: Vec<&str> = name.as_str().split('/').collect();
            let mut folder = &mut tree;
            let mut key_path = String::new();
            for (i, segment) in segments.iter().enumerate() {
                let is_file = i + 1 == segments.len();
                let key = resource_key(segment, is_file);
                key_path = if key_path.is_empty() { key.clone() } else { format!("{key_path}.{key}") };
                let path = segments[..=i].join("/");
                let owner = claimed.entry(key_path.clone()).or_insert_with(|| path.clone());
                ensure!(*owner == path, "{owner:?} and {path:?} would both be resources.{key_path}; rename one");
                if is_file {
                    folder.entries.insert(key, TreeEntry::File(name.clone()));
                } else {
                    let entry = folder.entries.entry(key).or_insert_with(|| TreeEntry::Folder(Self::default()));
                    let TreeEntry::Folder(inner) = entry else { bail!("{path:?} is both a file and a folder") };
                    folder = inner;
                }
            }
        }
        Ok(tree)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &TreeEntry)> {
        self.entries.iter().map(|(key, entry)| (key.as_str(), entry))
    }

    /// `export type <name> = { ... }`, for the generated `resources.d.luau`.
    pub fn definition(&self, name: &str) -> String {
        let mut text = format!("export type {name} = ");
        self.write_type(&mut text, 0);
        text.push('\n');
        text
    }

    fn write_type(&self, text: &mut String, depth: usize) {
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
                TreeEntry::File(name) => text.push_str(&format!("Resource, -- {}", name.as_str())),
                TreeEntry::Folder(inner) => {
                    inner.write_type(text, depth + 1);
                    text.push(',');
                }
            }
            text.push('\n');
        }
        text.push_str(&"    ".repeat(depth));
        text.push('}');
    }
}

/// The generated `resources.d.luau`: each half's tree as `KeyboardResources` and `HostResources`.
pub fn resource_definitions(keyboard: &ResourceTree, host: &ResourceTree) -> String {
    format!(
        "-- Generated from assets/ on every check; rewritten each time, so don't edit it.\n{}{}",
        keyboard.definition("KeyboardResources"),
        host.definition("HostResources")
    )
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

    #[test]
    fn finds_literal_names_with_either_quote() {
        let host = r#"local a = keyboard.resource("pet/idle.png") local b = script.resource( 'limits.json' ) local c = keyboard.resource(name)"#;
        assert_eq!(
            literal_resources(HOST_SCRIPT, host),
            vec![(ResourceKind::Host, "limits.json".to_owned()), (ResourceKind::Keyboard, "pet/idle.png".to_owned())]
        );
        assert_eq!(literal_resources(KEYBOARD_SCRIPT, r#"script.resource("a.svg")"#), vec![(ResourceKind::Keyboard, "a.svg".to_owned())]);
        assert!(literal_resources(KEYBOARD_SCRIPT, r#"keyboard.resource("a.svg")"#).is_empty());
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
            tree.definition("T"),
            "export type T = {\n    codes: Resource, -- codes.json\n    icons: {\n        clear: Resource, -- icons/clear.svg\n        night: {\n            rain: Resource, -- icons/night/rain.svg\n        },\n    },\n}\n"
        );
        assert_eq!(ResourceTree::of(&[]).unwrap().definition("T"), "export type T = {}\n");
    }

    #[test]
    fn paths_with_one_key_are_refused() {
        for clash in [&["icons/rain.svg", "icons/rain.png"][..], &["icons.svg", "icons/a.svg"], &["icons/a.svg", "icons.svg"], &["a-b.svg", "a_b.svg"]] {
            let error = ResourceTree::of(&names(clash)).unwrap_err().to_string();
            assert!(error.contains("rename one"), "{clash:?}: {error}");
        }
    }
}
