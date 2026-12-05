//! The script API as data, read from the type files in `crates/glassdeck-luau/types`: every global,
//! type, field and method, with its signature, its doc comment and the scripts that get it.

mod parse;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};

pub use parse::parse;

/// A kind of script, by the API it gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Script {
    /// A widget's `keyboard.luau`
    Widget,
    /// A key effect's `keyboard.luau`
    Effect,
    /// A canvas background's `keyboard.luau`
    Canvas,
    Host,
    Options,
    Bridge,
}

impl Script {
    pub const ALL: [Script; 6] = [
        Script::Widget,
        Script::Effect,
        Script::Canvas,
        Script::Host,
        Script::Options,
        Script::Bridge,
    ];

    /// The type files it gets, as glassdeck-slang's `ScriptTypes::definitions` loads them, which its
    /// `the_docs_know_which_type_files_each_script_gets` checks. Not here: `standard.d.luau` and the
    /// files made for each package, such as its options.
    pub fn files(self) -> &'static [&'static str] {
        match self {
            Script::Widget => &[
                "shared.d.luau",
                "forwarded-options.d.luau",
                "common.d.luau",
                "drawing.d.luau",
                "keyboard.d.luau",
            ],
            Script::Effect => &[
                "shared.d.luau",
                "forwarded-options.d.luau",
                "common.d.luau",
                "drawing.d.luau",
                "effect.d.luau",
            ],
            Script::Canvas => &["shared.d.luau", "forwarded-options.d.luau", "canvas.d.luau"],
            Script::Host => &["shared.d.luau", "common.d.luau", "host.d.luau"],
            Script::Options => &["options-api.d.luau"],
            Script::Bridge => &["bridge-api.d.luau"],
        }
    }
}

/// One type file.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    /// The comment the file starts with, when a blank line follows it
    pub doc: Option<String>,
    pub items: Vec<Item>,
}

impl File {
    pub fn scripts(&self) -> Vec<Script> {
        Script::ALL
            .into_iter()
            .filter(|script| script.files().contains(&self.name.as_str()))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: Name,
    pub kind: Kind,
    /// The comment lines right above it, without their `--`
    pub doc: Option<String>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    /// `declare name: ...` or `declare function name(...)`
    Global(String),
    /// `export type Name = ...` or `declare extern type Name with`; generics as written, such as `<T>`
    Type {
        name: String,
        generics: Option<String>,
    },
    /// A field of a global or type written over several lines
    Field { owner: String, name: String },
    /// A `function` in an extern type, called with `:`
    Method { owner: String, name: String },
}

impl Name {
    /// `system.gpu`, `Path:move`, `Widget`
    pub fn path(&self) -> String {
        match self {
            Name::Global(name) | Name::Type { name, .. } => name.clone(),
            Name::Field { owner, name } => format!("{owner}.{name}"),
            Name::Method { owner, name } => format!("{owner}:{name}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Written over several lines, so each field is an item of its own. `extends` are the types it's
    /// joined with by `&`, as in `export type Widget = OptionsEvent & {`
    Table { extends: Vec<String> },
    /// `(params) -> result`, with generics first when it has them; a method's leaves out `self`
    Function(String),
    /// Any other type, as written
    Value(String),
}

/// Every type file the scripts get.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub files: Vec<File>,
}

impl Reference {
    /// Reads `dir`, laid out as `crates/glassdeck-luau/types` is. A type file that no script gets is
    /// an error, as is one that's missing.
    pub fn read(dir: &Path) -> Result<Self> {
        let wanted: BTreeSet<&str> = Script::ALL
            .iter()
            .flat_map(|script| script.files().iter().copied())
            .collect();
        let found = type_files(dir)?;
        let unused: Vec<&String> = found
            .iter()
            .filter(|name| !wanted.contains(name.as_str()))
            .collect();
        ensure!(
            unused.is_empty(),
            "no script gets {unused:?}: add them to Script::files in glassdeck-docs"
        );
        let files = wanted
            .into_iter()
            .map(|name| {
                let path = dir.join(name);
                let text = fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))?;
                parse(name, &text)
            })
            .collect::<Result<_>>()?;
        Ok(Self { files })
    }

    /// Each item without a doc comment, as `file:line: path`
    pub fn undocumented(&self) -> Vec<String> {
        self.files
            .iter()
            .flat_map(|file| {
                file.items
                    .iter()
                    .filter(|item| item.doc.is_none())
                    .map(|item| format!("{}:{}: {}", file.name, item.line, item.name.path()))
            })
            .collect()
    }
}

fn type_files(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let name = entry?
            .file_name()
            .into_string()
            .map_err(|name| anyhow::anyhow!("{name:?} isn't UTF-8"))?;
        if name.ends_with(".d.luau") {
            names.push(name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_types() -> Reference {
        Reference::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../glassdeck-luau/types"))
            .unwrap()
    }

    #[test]
    fn every_item_has_a_doc_comment() {
        let undocumented = repo_types().undocumented();
        assert!(
            undocumented.is_empty(),
            "write a comment above each of these:\n{}",
            undocumented.join("\n")
        );
    }

    #[test]
    fn each_file_says_which_scripts_get_it() {
        let reference = repo_types();
        let scripts = |name: &str| {
            reference
                .files
                .iter()
                .find(|file| file.name == name)
                .unwrap()
                .scripts()
        };
        assert_eq!(
            scripts("shared.d.luau"),
            [Script::Widget, Script::Effect, Script::Canvas, Script::Host]
        );
        assert_eq!(scripts("drawing.d.luau"), [Script::Widget, Script::Effect]);
        assert_eq!(scripts("bridge-api.d.luau"), [Script::Bridge]);
    }
}
