mod lsp;
mod parse;
pub mod site;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use glassdeck_luau_check::definitions::ScriptApi;

pub use lsp::luau_lsp_docs;
pub use parse::parse;

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub doc: Option<String>,
    pub items: Vec<Item>,
}

impl File {
    pub fn scripts(&self) -> Vec<ScriptApi> {
        ScriptApi::ALL
            .into_iter()
            .filter(|script| script.documented().contains(&self.name.as_str()))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: Name,
    pub kind: Kind,
    pub doc: Option<String>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    Global(String),
    Type {
        name: String,
        generics: Option<String>,
    },
    Field { owner: String, name: String },
    Method { owner: String, name: String },
}

impl Name {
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
    /// Its fields are items of their own
    Table { extends: Vec<String> },
    /// Without a method's `self`
    Function(String),
    Value(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub files: Vec<File>,
}

impl Reference {
    /// A type file no script gets is an error, so a new one can't go undocumented.
    pub fn read(dir: &Path) -> Result<Self> {
        let wanted: BTreeSet<&str> = ScriptApi::ALL
            .into_iter()
            .flat_map(ScriptApi::documented)
            .collect();
        let found = type_files(dir)?;
        let unused: Vec<&String> = found
            .iter()
            .filter(|name| !wanted.contains(name.as_str()))
            .collect();
        ensure!(
            unused.is_empty(),
            "no script gets {unused:?}: add them to ScriptApi::files in glassdeck-luau-check"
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

/// docs/'s Markdown, each with its path under docs/ (`guides/first-widget.md`).
pub fn written_pages(dir: &Path) -> Result<Vec<site::Page>> {
    let mut pages = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                let relative: Vec<String> = path.strip_prefix(dir)?.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
                let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
                pages.push(site::Page { path: relative.join("/"), text });
            }
        }
    }
    pages.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(pages)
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
            [ScriptApi::Widget, ScriptApi::KeySet, ScriptApi::Layer, ScriptApi::Controller, ScriptApi::ScriptEffect, ScriptApi::ShaderEffect, ScriptApi::Canvas, ScriptApi::Host, ScriptApi::LayerHost]
        );
        assert_eq!(
            scripts("color.d.luau"),
            [ScriptApi::Widget, ScriptApi::KeySet, ScriptApi::Layer, ScriptApi::Controller, ScriptApi::ScriptEffect, ScriptApi::ShaderEffect, ScriptApi::Canvas, ScriptApi::Host, ScriptApi::LayerHost, ScriptApi::Options, ScriptApi::KeySetOptions]
        );
        assert_eq!(scripts("key-set-config.d.luau"), [ScriptApi::KeySetOptions]);
        assert_eq!(scripts("drawing.d.luau"), [ScriptApi::Widget, ScriptApi::KeySet, ScriptApi::Layer, ScriptApi::ScriptEffect]);
        assert_eq!(scripts("shader-script.d.luau"), [ScriptApi::ShaderEffect, ScriptApi::Canvas]);
        assert_eq!(scripts("bridge-api.d.luau"), [ScriptApi::Bridge]);
    }
}
