//! The docs site's Markdown: a reference page for each type file, and the hand-written pages from
//! docs/ with their samples, tables and links filled in.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_luau::standard::{FUNCTIONS, REMOVED, Standard};

use crate::parse::split_top;
use crate::{File, Item, Kind, Name, Reference, Script};

/// A page under the site's version folder: `path` is like `guides/first-widget.md`.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub path: String,
    pub text: String,
}

pub struct Version<'a> {
    pub api: &'a str,
    pub released: bool,
}

struct About {
    file: &'static str,
    slug: &'static str,
    title: &'static str,
    order: u32,
}

const ABOUT: &[About] = &[
    About { file: "keyboard.d.luau", slug: "widget", title: "Widget keyboard.luau", order: 1 },
    About { file: "effect.d.luau", slug: "effect", title: "Key effect keyboard.luau", order: 2 },
    About { file: "shader-effect.d.luau", slug: "shader-effect", title: "Shader key effect keyboard.luau", order: 3 },
    About { file: "canvas.d.luau", slug: "canvas", title: "Canvas keyboard.luau", order: 4 },
    About { file: "shader-script.d.luau", slug: "shader-script", title: "Shader scripts", order: 5 },
    About { file: "host.d.luau", slug: "host", title: "host.luau", order: 6 },
    About { file: "options-api.d.luau", slug: "options", title: "options.luau", order: 7 },
    About { file: "bridge-api.d.luau", slug: "bridge", title: "bridge.luau", order: 8 },
    About { file: "drawing.d.luau", slug: "drawing", title: "Drawing", order: 10 },
    About { file: "color.d.luau", slug: "color", title: "Colours", order: 11 },
    About { file: "shared.d.luau", slug: "shared", title: "format, locale and ease", order: 12 },
    About { file: "common.d.luau", slug: "common", title: "system and files", order: 13 },
    About { file: "forwarded-options.d.luau", slug: "forwarded-options", title: "Options in keyboard.luau", order: 14 },
];

fn about(file: &str) -> Result<&'static About> {
    ABOUT
        .iter()
        .find(|about| about.file == file)
        .with_context(|| format!("{file} has no page: add it to ABOUT in glassdeck-docs's site.rs"))
}

fn own_file(script: Script) -> &'static str {
    match script {
        Script::Widget => "keyboard.d.luau",
        Script::Effect => "effect.d.luau",
        Script::ShaderEffect => "shader-effect.d.luau",
        Script::Canvas => "canvas.d.luau",
        Script::Host => "host.d.luau",
        Script::Options => "options-api.d.luau",
        Script::Bridge => "bridge-api.d.luau",
    }
}

fn script_name(script: Script) -> &'static str {
    match script {
        Script::Widget => "a widget's keyboard.luau",
        Script::Effect => "a key effect's keyboard.luau",
        Script::ShaderEffect => "a shader key effect's keyboard.luau",
        Script::Canvas => "a canvas's keyboard.luau",
        Script::Host => "host.luau",
        Script::Options => "options.luau",
        Script::Bridge => "bridge.luau",
    }
}

pub fn pages(reference: &Reference, written: &[Page], read_sample: impl Fn(&str) -> Result<String>, version: &Version) -> Result<Vec<Page>> {
    let links = Links::new(reference, written)?;
    let mut pages = Vec::new();
    for file in &reference.files {
        let path = format!("reference/{}.md", about(&file.name)?.slug);
        let text = reference_page(file, &links, &path)?;
        pages.push(Page { path, text });
    }
    for page in written {
        let text = written_page(page, &links, &read_sample, version).with_context(|| format!("in docs/{}", page.path))?;
        pages.push(Page { path: page.path.clone(), text });
    }
    Ok(pages)
}

struct Target {
    page: String,
    anchor: String,
}

struct Links {
    /// (page slug, item path, where it is)
    items: Vec<(&'static str, String, Target)>,
    pages: BTreeSet<String>,
    /// Each type file's page, by file name
    files: BTreeMap<String, String>,
}

impl Links {
    fn new(reference: &Reference, written: &[Page]) -> Result<Self> {
        let mut items = Vec::new();
        let mut pages = BTreeSet::new();
        let mut files = BTreeMap::new();
        for file in &reference.files {
            let about = about(&file.name)?;
            let page = url(&format!("reference/{}.md", about.slug));
            let mut anchors = Anchors::default();
            for item in &file.items {
                let path = item.name.path();
                let anchor = anchors.add(&path);
                items.push((about.slug, path, Target { page: page.clone(), anchor }));
            }
            files.insert(file.name.clone(), page.clone());
            ensure!(pages.insert(page.clone()), "two pages at {page}");
        }
        for written in written {
            let page = url(&written.path);
            ensure!(pages.insert(page.clone()), "docs/{} is where a type file's page goes", written.path);
        }
        Ok(Self { items, pages, files })
    }

    /// `Ui:text`, or `host/script.every` when more than one page has the name
    fn item(&self, name: &str) -> Result<&Target> {
        let (page, path) = match name.split_once('/') {
            Some((page, path)) => (Some(page), path),
            None => (None, name),
        };
        let found: Vec<_> = self.items.iter().filter(|(slug, item, _)| item == path && page.is_none_or(|page| page == *slug)).collect();
        match found.as_slice() {
            [(_, _, target)] => Ok(target),
            [] => bail!("no item is called {name}"),
            more => {
                let names: Vec<String> = more.iter().map(|(slug, item, _)| format!("{slug}/{item}")).collect();
                bail!("{name} could be {}", names.join(" or "))
            }
        }
    }

    fn page(&self, path: &str) -> Result<String> {
        let page = if path.is_empty() || path.ends_with('/') { path.to_owned() } else { format!("{path}/") };
        ensure!(self.pages.contains(&page), "no page is at {path}");
        Ok(page)
    }
}

/// Heading ids as Astro makes them (github-slugger): lower case, punctuation dropped, and a repeat gets -1, -2...
#[derive(Default)]
struct Anchors(BTreeMap<String, usize>);

impl Anchors {
    fn add(&mut self, heading: &str) -> String {
        let slug: String = heading
            .to_lowercase()
            .chars()
            .filter_map(|c| match c {
                ' ' => Some('-'),
                c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
                _ => None,
            })
            .collect();
        let seen = self.0.entry(slug.clone()).or_default();
        *seen += 1;
        if *seen == 1 { slug } else { format!("{slug}-{}", *seen - 1) }
    }
}

/// Where a page is served under its version folder: `guides/clock.md` is `guides/clock/`
fn url(path: &str) -> String {
    let path = path.strip_suffix(".md").unwrap_or(path);
    let path = path.strip_suffix("index").unwrap_or(path);
    if path.is_empty() || path.ends_with('/') { path.to_owned() } else { format!("{path}/") }
}

/// Links are relative, so a page works in any version's folder.
fn href(from: &str, page: &str, anchor: Option<&str>) -> String {
    let depth = url(from).matches('/').count();
    let up = if depth == 0 { "./".to_owned() } else { "../".repeat(depth) };
    match anchor {
        Some(anchor) => format!("{up}{page}#{anchor}"),
        None => format!("{up}{page}"),
    }
}

fn reference_page(file: &File, links: &Links, path: &str) -> Result<String> {
    let about = about(&file.name)?;
    let mut out = format!(
        "---\ntitle: {}\nsidebar:\n  order: {}\ntableOfContents:\n  maxHeadingLevel: 2\n---\n\n",
        quoted(about.title),
        about.order
    );
    let scripts: Vec<String> = file
        .scripts()
        .into_iter()
        .map(|script| Ok(format!("[{}]({})", script_name(script), href(path, &file_page(own_file(script))?, None))))
        .collect::<Result<_>>()?;
    writeln!(out, "In {}. Type file: `{}`.\n", and_list(&scripts), file.name)?;
    if let Some(doc) = &file.doc {
        writeln!(out, "{}\n", prose(doc, links, path))?;
    }
    for item in &file.items {
        let level = match item.name {
            Name::Field { .. } | Name::Method { .. } => "###",
            Name::Global(_) | Name::Type { .. } => "##",
        };
        writeln!(out, "{level} `{}`\n", item.name.path())?;
        if let Some(signature) = signature(item) {
            writeln!(out, "```luau\n{signature}\n```\n")?;
        }
        if let Kind::Table { extends } = &item.kind
            && !extends.is_empty()
        {
            let parents: Vec<String> = extends
                .iter()
                .map(|parent| match links.item(parent) {
                    Ok(target) => format!("[`{parent}`]({})", href(path, &target.page, Some(&target.anchor))),
                    Err(_) => format!("`{parent}`"),
                })
                .collect();
            writeln!(out, "Also has everything {} has.\n", and_list(&parents))?;
        }
        if let Some(doc) = &item.doc {
            writeln!(out, "{}\n", prose(doc, links, path))?;
        }
    }
    Ok(out)
}

fn file_page(file: &str) -> Result<String> {
    Ok(url(&format!("reference/{}.md", about(file)?.slug)))
}

fn signature(item: &Item) -> Option<String> {
    let path = item.name.path();
    match (&item.name, &item.kind) {
        (_, Kind::Table { .. }) => None,
        (Name::Type { name, generics }, Kind::Value(ty) | Kind::Function(ty)) => {
            Some(format!("type {name}{} = {ty}", generics.as_deref().unwrap_or("")))
        }
        (_, Kind::Function(ty)) if reads_as_a_call(ty) => Some(format!("{path}{ty}")),
        (_, Kind::Function(ty) | Kind::Value(ty)) => Some(format!("{path}: {ty}")),
    }
}

/// `(x: number) -> string` reads well after the name; overloads and optional functions don't.
fn reads_as_a_call(ty: &str) -> bool {
    (ty.starts_with('(') || ty.starts_with('<')) && !ty.ends_with('?') && split_top(ty, '&').len() == 1 && split_top(ty, '|').len() == 1
}

/// A doc comment as Markdown: outside `code`, `<` is shown as itself and type files' names link to their pages.
fn prose(doc: &str, links: &Links, from: &str) -> String {
    doc.split('`')
        .enumerate()
        .map(|(i, part)| if i % 2 == 1 { part.to_owned() } else { file_links(&part.replace('<', "&lt;"), links, from) })
        .collect::<Vec<_>>()
        .join("`")
}

fn file_links(text: &str, links: &Links, from: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(".d.luau") {
        let start = rest[..at].rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(0, |i| i + 1);
        let end = at + ".d.luau".len();
        let name = &rest[start..end];
        out.push_str(&rest[..start]);
        match links.files.get(name) {
            Some(page) => write!(out, "[{name}]({})", href(from, page, None)).expect("writing to a String"),
            None => out.push_str(name),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn written_page(page: &Page, links: &Links, read_sample: &impl Fn(&str) -> Result<String>, version: &Version) -> Result<String> {
    let mut out = String::new();
    for line in page.text.lines() {
        let filled = match line.trim().strip_prefix("<!-- ").and_then(|marker| marker.strip_suffix(" -->")) {
            Some("version") => version_line(version),
            Some("scripts") => scripts_table(&page.path)?,
            Some("luau") => luau_library(),
            Some(marker) if marker.starts_with("sample ") => {
                let path = &marker["sample ".len()..];
                sample(path, &read_sample(path).with_context(|| format!("reading the sample {path}"))?)?
            }
            _ => line.to_owned(),
        };
        writeln!(out, "{filled}")?;
    }
    resolve_links(&out, links, &page.path)
}

/// `[text](ref:Ui:text)` links an item and `[text](page:guides/options)` a page.
fn resolve_links(text: &str, links: &Links, from: &str) -> Result<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        let target_at = at + 2;
        out.push_str(&rest[..target_at]);
        rest = &rest[target_at..];
        let end = rest.find(')').context("a link that never closes")?;
        let target = &rest[..end];
        if let Some(name) = target.strip_prefix("ref:") {
            let item = links.item(name)?;
            out.push_str(&href(from, &item.page, Some(&item.anchor)));
        } else if let Some(path) = target.strip_prefix("page:") {
            out.push_str(&href(from, &links.page(path)?, None));
        } else {
            out.push_str(target);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    Ok(out)
}

fn version_line(version: &Version) -> String {
    if version.released {
        format!("These pages are for API {}.", version.api)
    } else {
        format!("These pages are for API {}, on `main`: it isn't released yet.", version.api)
    }
}

fn sample(path: &str, text: &str) -> Result<String> {
    let language = match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("luau") => "luau",
        Some("json") => "json",
        Some("slang") => "hlsl", // Shiki has no Slang grammar, and Slang grew out of HLSL
        _ => bail!("{path}: samples are .luau, .json or .slang"),
    };
    ensure!(!text.contains("```"), "{path} has ``` in it, which would end its code block");
    Ok(format!("```{language} title={}\n{}\n```", quoted(path), text.replace("\r\n", "\n").trim_end()))
}

fn scripts_table(from: &str) -> Result<String> {
    let mut out = String::from("| Script | Its other pages |\n| --- | --- |\n");
    for script in Script::ALL {
        let own = about(own_file(script))?;
        let mut others: Vec<&About> = script.files().iter().map(|file| about(file)).collect::<Result<_>>()?;
        others.retain(|about| about.file != own.file);
        others.sort_by_key(|about| about.order);
        let others: Vec<String> = others.iter().map(|about| Ok(format!("[{}]({})", about.title, href(from, &file_page(about.file)?, None)))).collect::<Result<_>>()?;
        let others = if others.is_empty() { "None".to_owned() } else { others.join(", ") };
        writeln!(out, "| [{}]({}) | {others} |", script_name(script), href(from, &file_page(own.file)?, None))?;
    }
    Ok(out)
}

fn luau_library() -> String {
    let code = |names: &mut dyn Iterator<Item = String>| names.map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
    let mut out = format!("**Functions:** {}\n\n| Library | What scripts keep |\n| --- | --- |\n", code(&mut FUNCTIONS.iter().map(|name| name.to_string())));
    let repeatable: BTreeMap<&str, Vec<&str>> = Standard::Repeatable.libraries().collect();
    let mut missing_in_options = Vec::new();
    for (library, names) in Standard::All.libraries() {
        writeln!(out, "| `{library}` | {} |", code(&mut names.iter().map(|name| name.to_string()))).expect("writing to a String");
        match repeatable.get(library) {
            None => missing_in_options.push(library.to_owned()),
            Some(kept) => missing_in_options.extend(names.iter().filter(|name| !kept.contains(name)).map(|name| format!("{library}.{name}"))),
        }
    }
    write!(
        out,
        "\noptions.luau doesn't get {}, as each run has to give the same options.\n\n**Removed:** {}",
        and_list(&missing_in_options.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>()),
        code(&mut REMOVED.iter().map(|name| name.to_string()))
    )
    .expect("writing to a String");
    out
}

fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a string is JSON")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::parse;

    const TYPES: &str = "-- what ui draws with, from shared.d.luau
declare extern type Ui with
    -- a line of `text<T>`, drawn at <x>
    function text(self, text: string): ()
end

-- many or one
declare option: ((key: string) -> ()) & ((key: string, label: string) -> ())
";

    fn reference() -> Reference {
        Reference { files: vec![parse("drawing.d.luau", TYPES).unwrap(), parse("shared.d.luau", "-- a\ndeclare script: number\n").unwrap(), parse("host.d.luau", "-- b\ndeclare script: string\n").unwrap()] }
    }

    fn written(path: &str, text: &str) -> Vec<Page> {
        vec![Page { path: path.into(), text: text.into() }]
    }

    fn build(written: &[Page]) -> Result<Vec<Page>> {
        let version = Version { api: "0.3.4+b91cb327", released: false };
        pages(&reference(), written, |path| Ok(format!("-- {path}\r\nprint(1)\r\n")), &version)
    }

    fn page<'a>(pages: &'a [Page], path: &str) -> &'a str {
        &pages.iter().find(|page| page.path == path).unwrap().text
    }

    #[test]
    fn a_type_file_becomes_a_page_of_items() {
        let pages = build(&[]).unwrap();
        let drawing = page(&pages, "reference/drawing.md");
        assert!(drawing.starts_with("---\ntitle: \"Drawing\"\nsidebar:\n  order: 10\ntableOfContents:\n  maxHeadingLevel: 2\n---\n"), "{drawing}");
        assert!(drawing.contains("In [a widget's keyboard.luau](../../reference/widget/) and [a key effect's keyboard.luau](../../reference/effect/)."), "{drawing}");
        assert!(drawing.contains("what ui draws with, from [shared.d.luau](../../reference/shared/)"), "{drawing}");
        assert!(drawing.contains("### `Ui:text`\n\n```luau\nUi:text(text: string) -> ()\n```\n\na line of `text<T>`, drawn at &lt;x>"), "{drawing}");
        assert!(drawing.contains("## `option`\n\n```luau\noption: ((key: string) -> ()) & ((key: string, label: string) -> ())\n```"), "{drawing}");
    }

    #[test]
    fn links_name_an_item_or_a_page() {
        let pages = build(&written("guides/start.md", "See [text](ref:Ui:text), [host's](ref:host/script) and [it](page:reference/drawing).\n")).unwrap();
        assert_eq!(page(&pages, "guides/start.md"), "See [text](../../reference/drawing/#uitext), [host's](../../reference/host/#script) and [it](../../reference/drawing/).\n");
        for (text, problem) in [
            ("[x](ref:Ui:nothing)", "no item is called Ui:nothing"),
            ("[x](ref:script)", "script could be shared/script or host/script"),
            ("[x](page:guides/none)", "no page is at guides/none"),
        ] {
            let error = build(&written("index.md", text)).unwrap_err();
            assert_eq!(format!("{:#}", error), format!("in docs/index.md: {problem}"));
        }
    }

    #[test]
    fn markers_fill_in_samples_tables_and_the_version() {
        let pages = build(&written("index.md", "<!-- version -->\n<!-- sample content/x.luau -->\n<!-- luau -->\n")).unwrap();
        let index = page(&pages, "index.md");
        assert!(index.starts_with("These pages are for API 0.3.4+b91cb327, on `main`: it isn't released yet.\n```luau title=\"content/x.luau\"\n-- content/x.luau\nprint(1)\n```\n"), "{index}");
        assert!(index.contains("| `math` | `abs`, "), "{index}");
        assert!(index.contains("options.luau doesn't get `math.random`, `math.randomseed` and `os`"), "{index}");
        assert!(build(&written("index.md", "<!-- sample content/x.png -->\n")).is_err());
    }

    #[test]
    fn repeated_headings_get_numbered_anchors() {
        let mut anchors = Anchors::default();
        assert_eq!([anchors.add("Ui:text"), anchors.add("script.on_draw"), anchors.add("Ui:text")], ["uitext", "scripton_draw", "uitext-1"]);
    }

    #[test]
    fn the_repos_docs_build() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let reference = Reference::read(&root.join("crates/glassdeck-luau/types")).unwrap();
        let written = crate::written_pages(&root.join("docs")).unwrap();
        assert!(!written.is_empty());
        let version = Version { api: "0.0.0", released: true };
        let pages = pages(&reference, &written, |path| Ok(std::fs::read_to_string(root.join(path))?), &version).unwrap();
        for file in &reference.files {
            assert!(pages.iter().any(|page| page.path == format!("reference/{}.md", about(&file.name).unwrap().slug)));
        }
    }
}
