use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use serde::Serialize;

use crate::{Item, Name, Script, parse};

#[derive(Serialize)]
struct Entry {
    documentation: String,
}

/// luau-lsp's `--docs` file. `definitions` is the name in `--definitions:@glassdeck=...`, which its keys start with.
pub fn luau_lsp_docs<'a>(definitions: &str, files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<String> {
    let documented: BTreeSet<&str> = Script::ALL.iter().flat_map(|script| script.files().iter().copied()).collect();
    let parsed = files.into_iter().filter(|(name, _)| documented.contains(name)).map(|(name, text)| parse(name, text)).collect::<Result<Vec<_>>>()?;
    let items: Vec<&Item> = parsed.iter().flat_map(|file| &file.items).collect();
    let types: BTreeSet<&str> = items
        .iter()
        .filter_map(|item| match &item.name {
            Name::Type { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let entries: BTreeMap<String, Entry> = items
        .iter()
        .filter_map(|item| {
            let key = match &item.name {
                Name::Global(name) => format!("{definitions}/global/{name}"),
                Name::Type { name, .. } => format!("{definitions}/globaltype/{name}"),
                Name::Field { owner, name } if !types.contains(owner.as_str()) => format!("{definitions}/global/{owner}.{name}"),
                Name::Field { owner, name } | Name::Method { owner, name } => format!("{definitions}/globaltype/{owner}.{name}"),
            };
            Some((key, Entry { documentation: markdown(item.doc.as_deref()?) }))
        })
        .collect();
    Ok(serde_json::to_string(&entries)?)
}

/// Hover is markdown, where `<message>` in `bridge.on_<message>` would vanish as an HTML tag.
/// A doc as hover Markdown: `<` outside `code` would start HTML, so it's escaped there and only there.
fn markdown(doc: &str) -> String {
    doc.split('`').enumerate().map(|(i, part)| if i % 2 == 1 { part.to_owned() } else { part.replace('<', "\\<") }).collect::<Vec<_>>().join("`")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "-- the machine
declare system: {
    -- usage
    cpu: () -> number,
}

-- a ui
declare extern type Ui with
    -- a box
    function rect(self): ()
end

-- a widget
declare extern type Widget extends OptionsEvent with
    -- draws
    on_draw: (callback: () -> ()) -> ()
end

-- a press
export type Press = {
    -- bridge.on_<message>, or `bridge.on_<message>` in code
    age: number,
}
";

    #[test]
    fn each_doc_is_under_the_key_luau_lsp_looks_for() {
        let docs = luau_lsp_docs("@glassdeck", [("common.d.luau", SAMPLE), ("options.d.luau", "-- made for a package\ndeclare speed: number\n")]).unwrap();
        let docs: BTreeMap<String, BTreeMap<String, String>> = serde_json::from_str(&docs).unwrap();
        let found: Vec<(&str, &str)> = docs.iter().map(|(key, entry)| (key.as_str(), entry["documentation"].as_str())).collect();
        assert_eq!(
            found,
            [
                ("@glassdeck/global/system", "the machine"),
                ("@glassdeck/global/system.cpu", "usage"),
                ("@glassdeck/globaltype/Press", "a press"),
                ("@glassdeck/globaltype/Press.age", "bridge.on_\\<message>, or `bridge.on_<message>` in code"),
                ("@glassdeck/globaltype/Ui", "a ui"),
                ("@glassdeck/globaltype/Ui.rect", "a box"),
                ("@glassdeck/globaltype/Widget", "a widget"),
                ("@glassdeck/globaltype/Widget.on_draw", "draws"),
            ]
        );
    }
}
