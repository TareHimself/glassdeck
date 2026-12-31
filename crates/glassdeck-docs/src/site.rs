//! The docs site's Markdown: a reference page per global or type, and docs/'s pages with their samples filled in.

use std::collections::BTreeMap;
use std::fmt::Write;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_luau::keyboard::KeyId;
use glassdeck_luau::standard::{FUNCTIONS, REMOVED, Standard};

use crate::parse::split_top;
use glassdeck_luau_check::definitions::ScriptApi;

use crate::{File, Item, Kind, Name, Reference};

/// A page under the site's version folder: `path` is like `guides/first-widget.md`.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub path: String,
    pub text: String,
}

/// What the hand-written pages show from the repo, by paths from its root.
pub trait Repo {
    fn read(&self, path: &str) -> Result<String>;
    /// The names in a folder, with `/` after each folder's
    fn list(&self, folder: &str) -> Result<Vec<String>>;
    fn exists(&self, path: &str) -> bool;
}

/// A folder of reference pages; apps/docs's sidebar names each one.
pub struct Group {
    folder: &'static str,
}

const KEYBOARD: Group = Group { folder: "keyboard" };
const EFFECTS: Group = Group { folder: "effects" };
const SHADERS: Group = Group { folder: "shaders" };
const HOST: Group = Group { folder: "host" };
const EVERYWHERE: Group = Group { folder: "everywhere" };

const KB: &str = "keyboard.d.luau";
const KS: &str = "keys.d.luau";
const WI: &str = "widget.d.luau";
const EF: &str = "script-effect.d.luau";
const SE: &str = "shader-effect.d.luau";
const CV: &str = "canvas.d.luau";
const SS: &str = "shader-script.d.luau";
const HO: &str = "host.d.luau";
const HL: &str = "host-live.d.luau";
const OA: &str = "options-api.d.luau";
const BR: &str = "bridge-api.d.luau";
const DR: &str = "drawing.d.luau";
const CO: &str = "color.d.luau";
const SH: &str = "shared.d.luau";
const CM: &str = "common.d.luau";
const KO: &str = "keyboard-options.d.luau";
const KY: &str = "key-set.d.luau";
const KC: &str = "key-set-config.d.luau";
const KN: &str = "key-names.d.luau";
const LA: &str = "layer.d.luau";
const CT: &str = "controller.d.luau";

/// One reference page.
pub struct Spec {
    /// None for a page right under Reference
    group: Option<&'static Group>,
    slug: &'static str,
    title: &'static str,
    /// The sidebar's name for it, when it isn't the title
    label: Option<&'static str>,
    /// What it shows, in order, as (type file, name). The first is the page's own, and its fields are the sections.
    shows: &'static [(&'static str, &'static str)],
    /// The same things declared again in other files, or types the page shows inside its own
    covers: &'static [(&'static str, &'static str)],
    /// For a type that's part of a global, the global's name, so its members read as scripts write them: `script.every`
    part_of: Option<&'static str>,
}

const fn page(group: &'static Group, slug: &'static str, title: &'static str, shows: &'static [(&'static str, &'static str)]) -> Spec {
    Spec { group: Some(group), slug, title, label: None, shows, covers: &[], part_of: None }
}

pub const PAGES: &[Spec] = &[
    Spec { part_of: Some("script"), ..page(&KEYBOARD, "keyboard", "Keyboard", &[(KB, "Keyboard"), (KO, "OptionsEvent")]) },
    Spec { part_of: Some("script"), ..page(&KEYBOARD, "keys", "Keys", &[(KS, "Keys"), (KS, "Key")]) },
    Spec { label: Some("Widget script"), ..page(&KEYBOARD, "script", "script", &[(WI, "script"), (WI, "Widget")]) },
    Spec { label: Some("Key set script"), ..page(&KEYBOARD, "key-set", "script", &[(KY, "KeySet"), (KY, "Key"), (KC, "action"), (KC, "ActionFlags")]) },
    Spec { label: Some("Layer script"), ..page(&KEYBOARD, "layer", "script", &[(LA, "Layer"), (LA, "SubLayer"), (LA, "DynamicSubLayer"), (LA, "LayerKey")]) },
    Spec { covers: &[(KN, "keyboard")], ..page(&KEYBOARD, "keyboard-global", "keyboard", &[(KY, "keyboard")]) },
    Spec { label: Some("Controller script"), ..page(&KEYBOARD, "controller", "layers", &[(CT, "layers"), (CT, "ControlledLayer"), (CT, "script"), (CT, "ControllerScript")]) },
    page(
        &KEYBOARD,
        "ui",
        "Ui",
        &[
            (DR, "Ui"),
            (DR, "TextOptions"),
            (DR, "RectOptions"),
            (DR, "ImageOptions"),
            (DR, "SpriteOptions"),
            (DR, "BarOptions"),
            (DR, "GraphOptions"),
            (DR, "ArcOptions"),
            (DR, "ContainerOptions"),
            (DR, "GroupOptions"),
            (DR, "Box"),
            (DR, "Placement"),
            (DR, "Pinned"),
            (DR, "Boxed"),
            (DR, "Length"),
            (DR, "Paint"),
            (DR, "Shadow"),
            (DR, "Filter"),
        ],
    ),
    page(&KEYBOARD, "path", "path", &[(DR, "path"), (DR, "Path"), (DR, "PathOptions")]),
    page(&KEYBOARD, "sprite", "sprite", &[(DR, "sprite"), (DR, "Sprite"), (DR, "ManualSprite")]),
    page(&KEYBOARD, "bridge", "bridge", &[(KB, "bridge")]),
    page(&KEYBOARD, "drift", "drift", &[(KB, "drift")]),
    page(&KEYBOARD, "host", "host", &[(WI, "host")]),
    page(&KEYBOARD, "live", "live", &[(WI, "live")]),
    page(&EFFECTS, "script", "script", &[(EF, "script"), (EF, "ScriptEffect"), (EF, "Press"), (EF, "Area")]),
    Spec { label: Some("Canvas script"), ..page(&SHADERS, "canvas", "script", &[(CV, "script"), (CV, "Canvas")]) },
    Spec { label: Some("Shader effect script"), ..page(&SHADERS, "effect", "script", &[(SE, "script"), (SE, "ShaderEffect")]) },
    page(&SHADERS, "frame", "Frame", &[(SS, "Frame")]),
    Spec { shows: &[(HO, "script"), (HO, "any")], ..page(&HOST, "script", "script", &[]) },
    page(&HOST, "net", "net", &[(HO, "net"), (HO, "Request"), (HO, "Response"), (HO, "Socket")]),
    page(&HOST, "store", "store", &[(HO, "store")]),
    page(&HOST, "media", "media", &[(HO, "media"), (HO, "NowPlaying")]),
    page(&HOST, "audio", "audio", &[(HO, "audio")]),
    page(&HOST, "image", "image", &[(HO, "image")]),
    page(&HOST, "json", "json", &[(HO, "json")]),
    page(&HOST, "live", "live", &[(HL, "live")]),
    page(&HOST, "keyboard", "keyboard", &[(HO, "keyboard")]),
    page(&HOST, "bridge", "bridge", &[(HO, "bridge")]),
    page(&HOST, "bridge-luau", "bridge.luau", &[(BR, "KeyboardState"), (BR, "KeyboardEvent"), (BR, "HostEvent"), (BR, "Color")]),
    page(&EVERYWHERE, "system", "system", &[(CM, "system"), (CM, "Cpu"), (CM, "Memory"), (CM, "Disk"), (CM, "Network"), (CM, "Gpu"), (CM, "Battery"), (CM, "Temperature"), (CM, "MachineInfo")]),
    page(&EVERYWHERE, "format", "format", &[(SH, "format")]),
    page(&EVERYWHERE, "ease", "ease", &[(SH, "ease")]),
    page(&EVERYWHERE, "locale", "locale", &[(SH, "locale")]),
    page(&EVERYWHERE, "color", "color", &[(CO, "color"), (CO, "Color"), (CO, "Gradient")]),
    page(&EVERYWHERE, "resource", "Resource", &[(CM, "Resource"), (CM, "SpriteResource")]),
    Spec {
        group: None,
        slug: "options",
        title: "config.luau",
        label: Some("Options"),
        shows: &[
            (OA, "option"),
            (OA, "field"),
            (OA, "secret"),
            (OA, "section"),
            (OA, "heading"),
            (OA, "OptionHandle"),
            (OA, "Field"),
            (OA, "ColorField"),
            (OA, "RangeField"),
            (OA, "NumberField"),
            (OA, "ToggleField"),
            (OA, "TextField"),
            (OA, "ChoiceField"),
        ],
        covers: &[],
        part_of: None,
    },
];

/// The name on a page's chips for each script that gets it.
fn chip(script: ScriptApi) -> &'static str {
    match script {
        ScriptApi::Widget => "widget",
        ScriptApi::KeySet => "key set",
        ScriptApi::Layer => "layer",
        ScriptApi::Controller => "controller",
        ScriptApi::ScriptEffect => "effect",
        ScriptApi::ShaderEffect => "shader effect",
        ScriptApi::Canvas => "canvas",
        ScriptApi::Host => "host.luau",
        ScriptApi::LayerHost => "layer host.luau",
        ScriptApi::Options => "config.luau",
        ScriptApi::KeySetOptions => "key set or layer config.luau",
        ScriptApi::Bridge => "bridge.luau",
    }
}

pub fn pages(reference: &Reference, written: &[Page], repo: &impl Repo) -> Result<Vec<Page>> {
    build(PAGES, reference, written, repo)
}

fn build(specs: &'static [Spec], reference: &Reference, written: &[Page], repo: &impl Repo) -> Result<Vec<Page>> {
    let plans: Vec<Plan> = specs.iter().map(|spec| plan(spec, reference).with_context(|| format!("planning {}", spec.path()))).collect::<Result<_>>()?;
    check_every_item_is_on_a_page(reference, &plans)?;
    let links = Links::new(&plans, written)?;
    let mut pages = Vec::new();
    for (order, plan) in plans.iter().enumerate() {
        let path = plan.spec.path();
        pages.push(Page { text: reference_page(plan, order, &links, &path)?, path });
    }
    for page in written {
        let text = written_page(page, &links, repo).with_context(|| format!("in docs/{}", page.path))?;
        pages.push(Page { path: page.path.clone(), text });
    }
    Ok(pages)
}

impl Spec {
    fn folder(&self) -> &'static str {
        self.group.map_or(self.slug, |group| group.folder)
    }

    fn path(&self) -> String {
        match self.group {
            Some(group) => format!("reference/{}/{}.md", group.folder, self.slug),
            None => format!("reference/{}.md", self.slug),
        }
    }
}

/// How a page has an item: shown, shown as part of a type that extends its own, or standing for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    Shown,
    Inherited,
    Covered,
}

struct Target<'a> {
    file: &'a str,
    name: &'a Name,
    /// None for the top of the page
    anchor: Option<String>,
    reach: Reach,
}

struct Plan<'a> {
    spec: &'static Spec,
    scripts: Vec<ScriptApi>,
    intro: Vec<&'a str>,
    /// For a page that's one value, shown under the intro
    signature: Option<String>,
    /// The types the page's own type extends
    extends: Vec<String>,
    sections: Vec<Section<'a>>,
    targets: Vec<Target<'a>>,
}

struct Section<'a> {
    heading: String,
    anchor: String,
    doc: Option<&'a str>,
    /// On one line: it's wrapped when written out
    signature: Option<String>,
    /// For a function, what it gives back, split from its signature so a type's fields can be put in its place
    call: Option<Call>,
    fields: Vec<Row<'a>>,
    extends: Vec<String>,
}

struct Call {
    name: String,
    params: String,
    result: String,
}

struct Row<'a> {
    owner: String,
    name: String,
    anchor: String,
    ty: String,
    doc: Option<&'a str>,
}

struct Declaration<'a> {
    file: &'a File,
    root: &'a Item,
    members: Vec<&'a Item>,
}

fn root_name(item: &Item) -> &str {
    match &item.name {
        Name::Global(name) | Name::Type { name, .. } => name,
        Name::Field { owner, .. } | Name::Method { owner, .. } => owner,
    }
}

fn declaration<'a>(reference: &'a Reference, file: &str, name: &str) -> Result<Declaration<'a>> {
    let file = reference.files.iter().find(|found| found.name == file).with_context(|| format!("there's no {file}"))?;
    let root = file
        .items
        .iter()
        .find(|item| matches!(&item.name, Name::Global(found) | Name::Type { name: found, .. } if found == name))
        .with_context(|| format!("{} declares no {name}", file.name))?;
    let members = file
        .items
        .iter()
        .filter(|item| matches!(&item.name, Name::Field { owner, .. } | Name::Method { owner, .. } if owner == name))
        .collect();
    Ok(Declaration { file, root, members })
}

fn type_named<'a>(reference: &'a Reference, name: &str) -> Result<Declaration<'a>> {
    let file = reference
        .files
        .iter()
        .find(|file| file.items.iter().any(|item| matches!(&item.name, Name::Type { name: found, .. } if found == name)))
        .with_context(|| format!("no type file declares {name}"))?;
    declaration(reference, &file.name, name)
}

/// What a type's parents add to it, nearest first.
fn inherited<'a>(reference: &'a Reference, root: &Item) -> Result<Vec<Declaration<'a>>> {
    let mut found = Vec::new();
    if let Kind::Table { extends } = &root.kind {
        for parent in extends {
            let parent = type_named(reference, parent)?;
            let above = inherited(reference, parent.root)?;
            found.push(parent);
            found.extend(above);
        }
    }
    Ok(found)
}

fn plan<'a>(spec: &'static Spec, reference: &'a Reference) -> Result<Plan<'a>> {
    let shown: Vec<Declaration> = spec.shows.iter().map(|(file, name)| declaration(reference, file, name)).collect::<Result<_>>()?;
    let covered: Vec<Declaration> = spec.covers.iter().map(|(file, name)| declaration(reference, file, name)).collect::<Result<_>>()?;
    // Covering the same global for other scripts makes the page theirs too; covering a parent type, like OptionsEvent, doesn't.
    let same_globals = covered.iter().filter(|other| shown.iter().any(|own| root_name(own.root) == root_name(other.root)));
    let mut scripts: Vec<ScriptApi> = shown.iter().chain(same_globals).flat_map(|declaration| declaration.file.scripts()).collect();
    scripts.sort();
    scripts.dedup();
    let mut plan = Plan { spec, scripts, intro: Vec::new(), signature: None, extends: Vec::new(), sections: Vec::new(), targets: Vec::new() };
    let mut headings = Anchors::default();
    let first = shown.first().context("a page that shows nothing")?;
    let alias = match (&first.root.name, &first.root.kind) {
        (Name::Global(_), Kind::Value(ty)) => shown.iter().position(|declaration| matches!(&declaration.root.name, Name::Type { name, .. } if name == ty)),
        _ => None,
    };
    let mut rest: Vec<&Declaration> = shown.iter().skip(1).collect();
    plan.targets.push(Target { file: &first.file.name, name: &first.root.name, anchor: None, reach: Reach::Shown });
    match (alias, &first.root.kind) {
        (Some(index), _) => {
            let own = &shown[index];
            rest.retain(|declaration| !std::ptr::eq(*declaration, own));
            plan.intro.extend(first.root.doc.as_deref());
            plan.intro.extend(own.root.doc.as_deref());
            plan.targets.push(Target { file: &own.file.name, name: &own.root.name, anchor: None, reach: Reach::Shown });
            let owner = root_name(first.root);
            add_members(&mut plan, &mut headings, owner, own, Reach::Shown);
            for parent in inherited(reference, own.root)? {
                add_members(&mut plan, &mut headings, owner, &parent, Reach::Inherited);
            }
        }
        (None, Kind::Table { extends }) => {
            plan.intro.extend(first.root.doc.as_deref());
            plan.extends.clone_from(extends);
            add_members(&mut plan, &mut headings, spec.part_of.unwrap_or(root_name(first.root)), first, Reach::Shown);
        }
        (None, Kind::Value(_)) if matches!(first.root.name, Name::Global(_)) => {
            plan.intro.extend(first.root.doc.as_deref());
            plan.signature = signature(first.root);
        }
        (None, _) => {
            plan.targets.pop();
            plan.intro.extend(first.file.doc.as_deref());
            rest.insert(0, first);
        }
    }
    for declaration in rest {
        if !add_as_result(&mut plan, declaration) {
            add_declaration(&mut plan, &mut headings, declaration);
        }
    }
    for declaration in &covered {
        for item in [declaration.root].into_iter().chain(declaration.members.iter().copied()) {
            plan.targets.push(Target { file: &declaration.file.name, name: &item.name, anchor: None, reach: Reach::Covered });
        }
    }
    Ok(plan)
}

/// A type of fields alone, which reads best as a table.
fn is_record(declaration: &Declaration) -> bool {
    matches!(declaration.root.kind, Kind::Table { .. }) && declaration.members.iter().all(|item| matches!(item.name, Name::Field { .. }))
}

/// The table rows for a record's fields, each with an anchor of its own.
fn record_rows<'a>(plan: &mut Plan<'a>, declaration: &Declaration<'a>) -> Vec<Row<'a>> {
    let name = root_name(declaration.root);
    let owner = Anchors::default().add(name);
    let mut rows = Vec::new();
    for item in &declaration.members {
        let Name::Field { name: field, .. } = &item.name else { unreachable!("a record has only fields") };
        let anchor = format!("{owner}-{}", Anchors::default().add(field));
        plan.targets.push(Target { file: &declaration.file.name, name: &item.name, anchor: Some(anchor.clone()), reach: Reach::Shown });
        let ty = match &item.kind {
            Kind::Function(ty) | Kind::Value(ty) => ty.clone(),
            Kind::Table { .. } => "{ ... }".into(),
        };
        rows.push(Row { owner: name.to_owned(), name: field.clone(), anchor, ty, doc: item.doc.as_deref() });
    }
    rows
}

/// Puts a record one function on the page gives back under that function, as `system.gpu()` shows `Gpu`, and says whether it did.
fn add_as_result<'a>(plan: &mut Plan<'a>, declaration: &Declaration<'a>) -> bool {
    let name = root_name(declaration.root);
    if !is_record(declaration) || matches!(&declaration.root.kind, Kind::Table { extends } if !extends.is_empty()) {
        return false;
    }
    let mut giving_it = plan.sections.iter().enumerate().filter(|(_, section)| section.call.as_ref().is_some_and(|call| result_name(&call.result) == Some(name)));
    let (Some((index, _)), None) = (giving_it.next(), giving_it.next()) else { return false };
    let anchor = plan.sections[index].anchor.clone();
    plan.targets.push(Target { file: &declaration.file.name, name: &declaration.root.name, anchor: Some(anchor), reach: Reach::Shown });
    let rows = record_rows(plan, declaration);
    let inline = format!("{{ {} }}", rows.iter().map(|row| format!("{}: {}", row.name, row.ty)).collect::<Vec<_>>().join(", "));
    let section = &mut plan.sections[index];
    let call = section.call.as_ref().expect("found by its call");
    section.signature = Some(format!("{}{}: {}", call.name, call.params, call.result.replacen(name, &inline, 1)));
    section.fields = rows;
    true
}

/// `Gpu` for a function that gives back `Gpu`, `Gpu?` or `{ Gpu }`
fn result_name(result: &str) -> Option<&str> {
    let name = result.strip_suffix('?').unwrap_or(result);
    let name = name.strip_prefix("{ ").and_then(|inner| inner.strip_suffix(" }")).unwrap_or(name);
    name.chars().all(|c| c.is_alphanumeric() || c == '_').then_some(name)
}

/// A declaration that isn't the page's own: a heading, and its fields as a table or as headings of their own.
fn add_declaration<'a>(plan: &mut Plan<'a>, headings: &mut Anchors, declaration: &Declaration<'a>) {
    let root = declaration.root;
    let name = root_name(root).to_owned();
    let is_function = matches!(root.kind, Kind::Function(_));
    let heading = if is_function { format!("{name}()") } else { name.clone() };
    let anchor = headings.add(&heading);
    plan.targets.push(Target { file: &declaration.file.name, name: &root.name, anchor: Some(anchor.clone()), reach: Reach::Shown });
    let mut section =
        Section { heading, anchor, doc: root.doc.as_deref(), signature: signature(root), call: None, fields: Vec::new(), extends: Vec::new() };
    if is_record(declaration) {
        if let Kind::Table { extends } = &root.kind {
            section.extends.clone_from(extends);
        }
        section.fields = record_rows(plan, declaration);
        plan.sections.push(section);
    } else {
        plan.sections.push(section);
        add_members(plan, headings, &name, declaration, Reach::Shown);
    }
}

/// Each field or method as a heading, under `owner`: `script` for Widget's, as scripts write them.
fn add_members<'a>(plan: &mut Plan<'a>, headings: &mut Anchors, owner: &str, declaration: &Declaration<'a>, reach: Reach) {
    for item in &declaration.members {
        let (separator, name) = match &item.name {
            Name::Field { name, .. } => (".", name),
            Name::Method { name, .. } => (":", name),
            Name::Global(_) | Name::Type { .. } => unreachable!("members are fields and methods"),
        };
        let shown_as = format!("{owner}{separator}{name}");
        let call = if matches!(item.kind, Kind::Function(_)) { "()" } else { "" };
        let heading = format!("{shown_as}{call}");
        let anchor = headings.add(&heading);
        plan.targets.push(Target { file: &declaration.file.name, name: &item.name, anchor: Some(anchor.clone()), reach });
        let call = match &item.kind {
            Kind::Function(ty) => split_call(ty).and_then(|(params, result)| {
                Some(Call { name: shown_as.clone(), params: params.to_owned(), result: result?.to_owned() })
            }),
            _ => None,
        };
        plan.sections.push(Section {
            heading,
            anchor,
            doc: item.doc.as_deref(),
            signature: member_signature(&shown_as, &item.kind),
            call,
            fields: Vec::new(),
            extends: Vec::new(),
        });
    }
}

fn check_every_item_is_on_a_page(reference: &Reference, plans: &[Plan]) -> Result<()> {
    let mut missing = Vec::new();
    for file in &reference.files {
        for item in &file.items {
            let path = item.name.path();
            let on_a_page = plans.iter().flat_map(|plan| &plan.targets).any(|target| target.file == file.name && target.name.path() == path && target.reach != Reach::Inherited);
            if !on_a_page {
                missing.push(format!("{}: {path}", file.name));
            }
        }
    }
    ensure!(missing.is_empty(), "no page shows these, so add them to PAGES in glassdeck-docs's site.rs:\n{}", missing.join("\n"));
    Ok(())
}

struct Link {
    folder: &'static str,
    path: String,
    is_type: bool,
    /// The scripts the page is for
    scripts: Vec<ScriptApi>,
    page: String,
    anchor: Option<String>,
    reach: Reach,
}

struct Links {
    /// In page order, so the first page wins among those that inherit an item
    items: Vec<Link>,
    pages: Vec<String>,
    /// The first page showing something from each type file, by file name
    files: BTreeMap<String, String>,
}

impl Links {
    fn new(plans: &[Plan], written: &[Page]) -> Result<Self> {
        let mut items = Vec::new();
        let mut pages = Vec::new();
        let mut files = BTreeMap::new();
        for plan in plans {
            let page = url(&plan.spec.path());
            for target in &plan.targets {
                if target.reach == Reach::Shown {
                    files.entry(target.file.to_owned()).or_insert_with(|| page.clone());
                }
                items.push(Link {
                    folder: plan.spec.folder(),
                    path: target.name.path(),
                    is_type: matches!(target.name, Name::Type { .. }),
                    scripts: plan.scripts.clone(),
                    page: page.clone(),
                    anchor: target.anchor.clone(),
                    reach: target.reach,
                });
            }
            ensure!(!pages.contains(&page), "two pages at {page}");
            pages.push(page);
        }
        for written in written {
            let page = url(&written.path);
            ensure!(!pages.contains(&page), "docs/{} is where a reference page goes", written.path);
            pages.push(page);
        }
        Ok(Self { items, pages, files })
    }

    /// `Ui:text`, or `host/script.every` when the name is on more than one page
    fn item(&self, name: &str) -> Result<&Link> {
        let (folder, path) = match name.split_once('/') {
            Some((folder, path)) => (Some(folder), path),
            None => (None, name),
        };
        let found: Vec<&Link> = self.items.iter().filter(|link| link.path == path && folder.is_none_or(|folder| folder == link.folder)).collect();
        let best = found.iter().map(|link| link.reach).min().with_context(|| format!("no item is called {name}"))?;
        let found: Vec<&Link> = found.into_iter().filter(|link| link.reach == best).collect();
        match found.as_slice() {
            [link] => Ok(link),
            [first, ..] if best == Reach::Inherited => Ok(first),
            more => {
                let mut names: Vec<String> = more.iter().map(|link| format!("{}/{path}", link.folder)).collect();
                names.dedup();
                bail!("{name} could be {}", names.join(" or "))
            }
        }
    }

    /// A type the page's scripts can use (bridge.luau has its own `Color`), the one in the page's folder if there are two.
    fn type_link(&self, name: &str, on: &Plan) -> Result<Option<&Link>> {
        let usable = |link: &&Link| link.is_type && link.path == name && link.scripts.iter().any(|script| on.scripts.contains(script));
        let found: Vec<&Link> = self.items.iter().filter(usable).collect();
        let Some(best) = found.iter().map(|link| link.reach).min() else { return Ok(None) };
        let mut found: Vec<&Link> = found.into_iter().filter(|link| link.reach == best).collect();
        if found.len() > 1 && found.iter().any(|link| link.folder == on.spec.folder()) {
            found.retain(|link| link.folder == on.spec.folder());
        }
        match found.as_slice() {
            [link] => Ok(Some(link)),
            more => bail!("{name} in {} could be on {}", on.spec.path(), more.iter().map(|link| link.page.as_str()).collect::<Vec<_>>().join(" or ")),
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
    let path = match path.strip_suffix("index") {
        Some(folder) if folder.is_empty() || folder.ends_with('/') => folder,
        _ => path,
    };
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

fn reference_page(plan: &Plan, order: usize, links: &Links, path: &str) -> Result<String> {
    let spec = plan.spec;
    let mut out = format!("---\ntitle: {}\ncode: true\n", quoted(spec.title));
    let chips: Vec<&str> = plan.scripts.iter().map(|script| chip(*script)).collect();
    writeln!(out, "scripts: {}", serde_json::to_string(&chips)?)?;
    writeln!(out, "sidebar:\n  order: {order}")?;
    if let Some(label) = spec.label {
        writeln!(out, "  label: {}", quoted(label))?;
    }
    out.push_str("tableOfContents:\n  maxHeadingLevel: 2\n---\n\n");
    for doc in &plan.intro {
        writeln!(out, "{}\n", prose(doc, links, path))?;
    }
    if let Some(signature) = &plan.signature {
        writeln!(out, "{}\n", signature_block(signature, links, path, plan)?)?;
    }
    if !plan.extends.is_empty() {
        writeln!(out, "{}\n", takes_fields_too(spec.title, &plan.extends, links, path, plan)?)?;
    }
    for section in &plan.sections {
        writeln!(out, "## {}\n", section.heading)?;
        if let Some(doc) = section.doc {
            writeln!(out, "{}\n", prose(doc, links, path))?;
        }
        if let Some(signature) = &section.signature {
            writeln!(out, "{}\n", signature_block(signature, links, path, plan)?)?;
        }
        if !section.fields.is_empty() {
            out.push_str("<div class=\"fields\">\n");
            for row in &section.fields {
                writeln!(
                    out,
                    "<div class=\"field\"><h4 id=\"{}\"><span class=\"sr-only\">{}.</span>{}</h4> <code>{}</code> <span>{}</span></div>",
                    row.anchor,
                    row.owner,
                    row.name,
                    linked_type(&row.ty, links, path, plan)?,
                    row.doc.map(|doc| prose_html(doc, links, path)).unwrap_or_default()
                )?;
            }
            out.push_str("</div>\n\n");
        }
        if !section.extends.is_empty() {
            writeln!(out, "{}\n", takes_fields_too(&section.heading, &section.extends, links, path, plan)?)?;
        }
    }
    Ok(out)
}

/// "It takes `Keyboard`'s fields too.", with each parent linked
fn takes_fields_too(heading: &str, extends: &[String], links: &Links, path: &str, plan: &Plan) -> Result<String> {
    let parents: Vec<String> = extends
        .iter()
        .map(|parent| {
            let link = links.type_link(parent, plan)?.with_context(|| format!("{parent}, which {heading} extends, isn't on a page"))?;
            Ok(format!("[`{parent}`]({})", href(path, &link.page, link.anchor.as_deref())))
        })
        .collect::<Result<_>>()?;
    Ok(format!("It takes {}'s fields too.", and_list(&parents)))
}

/// A signature as Luau, with `link` options that apps/docs's type-links plugin turns into links: `line:start-end href` for each type name.
fn signature_block(signature: &str, links: &Links, from: &str, on: &Plan) -> Result<String> {
    let code = wrap(signature);
    let mut out = String::from("```luau");
    for (line_index, line) in code.lines().enumerate() {
        for name in type_names(line) {
            if let Some(link) = links.type_link(&line[name.clone()], on)? {
                let column = |at: usize| line[..at].encode_utf16().count();
                let target = href(from, &link.page, link.anchor.as_deref());
                write!(out, " link=\"{line_index}:{}-{} {target}\"", column(name.start), column(name.end))?;
            }
        }
    }
    Ok(format!("{out}\n{code}\n```"))
}

/// A field's type as HTML, with its type names linked
fn linked_type(ty: &str, links: &Links, from: &str, on: &Plan) -> Result<String> {
    let mut out = String::new();
    let mut done = 0;
    for name in type_names(ty) {
        if let Some(link) = links.type_link(&ty[name.clone()], on)? {
            write!(out, "{}<a href=\"{}\">{}</a>", escape(&ty[done..name.start]), href(from, &link.page, link.anchor.as_deref()), &ty[name.clone()])?;
            done = name.end;
        }
    }
    out.push_str(&escape(&ty[done..]));
    Ok(out)
}

/// Names where a type goes: not call, field or parameter names, quoted text, or the name `type X =` declares.
fn type_names(line: &str) -> Vec<std::ops::Range<usize>> {
    let start = if line.starts_with("type ") { line.find('=').map_or(0, |at| at + 1) } else { 0 };
    let bytes = line.as_bytes();
    let is_word = |at: usize| bytes.get(at).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    let mut names = Vec::new();
    let mut quote = None;
    let mut at = start;
    while at < bytes.len() {
        let b = bytes[at];
        match quote {
            Some(open) => {
                if b == open {
                    quote = None;
                }
                at += 1;
            }
            None if b == b'"' || b == b'\'' => {
                quote = Some(b);
                at += 1;
            }
            None if is_word(at) && !b.is_ascii_digit() => {
                let end = (at..).find(|&next| !is_word(next)).expect("a line ends");
                let before = at.checked_sub(1).map(|before| bytes[before]);
                let after = bytes.get(end).copied();
                if !matches!(before, Some(b'.' | b':')) && !matches!(after, Some(b'.' | b':' | b'(')) {
                    names.push(at..end);
                }
                at = end;
            }
            None => at += 1,
        }
    }
    names
}

fn signature(item: &Item) -> Option<String> {
    match (&item.name, &item.kind) {
        (_, Kind::Table { .. }) => None,
        (Name::Type { name, generics }, Kind::Value(ty) | Kind::Function(ty)) => Some(format!("type {name}{} = {ty}", generics.as_deref().unwrap_or(""))),
        (name, kind) => member_signature(&name.path(), kind),
    }
}

/// `name(x: number): string` when the type reads well as a call; overloads and optional functions don't.
fn member_signature(name: &str, kind: &Kind) -> Option<String> {
    Some(match kind {
        Kind::Table { .. } => return None,
        Kind::Function(ty) => match split_call(ty) {
            Some((params, Some(result))) => format!("{name}{params}: {result}"),
            Some((params, None)) => format!("{name}{params}"),
            None => format!("{name}: {ty}"),
        },
        Kind::Value(ty) => format!("{name}: {ty}"),
    })
}

/// `(x: number) -> string` as `(x: number)` and `string`; None for overloads and optional functions.
fn split_call(ty: &str) -> Option<(&str, Option<&str>)> {
    if !(ty.starts_with('(') || ty.starts_with('<')) {
        return None;
    }
    let mut depth = 0;
    let mut previous = ' ';
    for (at, c) in ty.char_indices() {
        match c {
            '(' | '{' | '<' => depth += 1,
            '>' if previous == '-' => {}
            ')' | '}' | '>' => {
                depth -= 1;
                if depth == 0 && c == ')' {
                    let result = ty[at + 1..].trim().strip_prefix("->")?.trim();
                    return Some((&ty[..=at], (result != "()").then_some(result)));
                }
            }
            _ => {}
        }
        previous = c;
    }
    None
}

/// A long line's last table over the lines after it, as many fields to a line as fit
fn wrap(line: &str) -> String {
    const LONG: usize = 88;
    const FIELDS_WIDE: usize = 60;
    const INDENT: &str = "    ";
    if line.len() <= LONG {
        return line.to_owned();
    }
    let Some(open) = line.rfind("{ ") else { return line.to_owned() };
    let mut depth = 0;
    let close = line[open..].char_indices().find_map(|(at, c)| {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + at);
                }
            }
            _ => {}
        }
        None
    });
    let Some(close) = close else { return line.to_owned() };
    let inner = line[open + 1..close].trim();
    if inner.contains('{') {
        return line.to_owned();
    }
    let fields: Vec<&str> = split_top(inner, ',').into_iter().map(str::trim).filter(|field| !field.is_empty()).collect();
    let mut lines: Vec<String> = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        let field = if index + 1 < fields.len() { format!("{field},") } else { (*field).to_owned() };
        match lines.last_mut() {
            Some(last) if last.len() + 1 + field.len() <= FIELDS_WIDE => {
                last.push(' ');
                last.push_str(&field);
            }
            _ => lines.push(format!("{INDENT}{field}")),
        }
    }
    format!("{}{{\n{}\n}}{}", &line[..open], lines.join("\n"), &line[close + 1..])
}

/// A doc comment as Markdown: outside `code`, `<` is shown as itself and type files' names link to their pages.
fn prose(doc: &str, links: &Links, from: &str) -> String {
    doc.split('`')
        .enumerate()
        .map(|(i, part)| if i % 2 == 1 { part.to_owned() } else { file_links(&part.replace('<', "&lt;"), links, from, false) })
        .collect::<Vec<_>>()
        .join("`")
}

/// A doc comment as HTML, for a table's rows
fn prose_html(doc: &str, links: &Links, from: &str) -> String {
    doc.split('`')
        .enumerate()
        .map(|(i, part)| if i % 2 == 1 { format!("<code>{}</code>", escape(part)) } else { file_links(&escape(part), links, from, true) })
        .collect()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn file_links(text: &str, links: &Links, from: &str, html: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(".d.luau") {
        let start = rest[..at].rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(0, |i| i + 1);
        let end = at + ".d.luau".len();
        let name = &rest[start..end];
        out.push_str(&rest[..start]);
        match links.files.get(name) {
            Some(page) if html => write!(out, "<a href=\"{}\">{name}</a>", href(from, page, None)).expect("writing to a String"),
            Some(page) => write!(out, "[{name}]({})", href(from, page, None)).expect("writing to a String"),
            None => out.push_str(name),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn written_page(page: &Page, links: &Links, repo: &impl Repo) -> Result<String> {
    let mut out = String::new();
    let mut in_code = false;
    for line in page.text.lines() {
        let fence = line.trim_start().starts_with("```");
        let filled = match line.trim().strip_prefix("<!-- ").and_then(|marker| marker.strip_suffix(" -->")) {
            _ if in_code || fence => line.to_owned(),
            Some("luau") => luau_library(),
            Some("keys") => key_ids(),
            Some(marker) if marker.starts_with("sample ") => {
                let (path, from) = marker["sample ".len()..].split_once(' ').map_or((&marker["sample ".len()..], None), |(path, from)| (path, Some(from)));
                let text = repo.read(path).with_context(|| format!("reading the sample {path}"))?;
                sample(path, &text, from)?
            }
            Some(marker) if marker.starts_with("package ") => package(&page.path, &marker["package ".len()..], repo)?,
            _ => resolve_links(line, links, &page.path)?,
        };
        in_code ^= fence;
        writeln!(out, "{filled}")?;
    }
    Ok(out)
}

/// `[text](ref:Ui:text)` and `href="ref:Ui:text"` link an item, `page:guides/options` a page.
fn resolve_links(text: &str, links: &Links, from: &str) -> Result<String> {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let next = [("](", ')'), ("href=\"", '"')].into_iter().filter_map(|(open, close)| rest.find(open).map(|at| (at + open.len(), close))).min();
        let Some((target_at, close)) = next else { break };
        out.push_str(&rest[..target_at]);
        rest = &rest[target_at..];
        let end = rest.find(close).context("a link that never closes")?;
        let target = &rest[..end];
        if let Some(name) = target.strip_prefix("ref:") {
            let item = links.item(name)?;
            out.push_str(&href(from, &item.page, item.anchor.as_deref()));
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

/// A sample, whole or from the top-level statement that starts with `from`
fn sample(path: &str, text: &str, from: Option<&str>) -> Result<String> {
    let language = match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("luau") => "luau",
        Some("json") => "json",
        Some("slang") => "hlsl", // Shiki has no Slang grammar, and Slang grew out of HLSL
        _ => bail!("{path}: samples are .luau, .json or .slang"),
    };
    let text = text.replace("\r\n", "\n");
    let code = match from {
        Some(from) => statement(&text, from).with_context(|| format!("{path} has no line that starts with {from:?}"))?,
        None => text.trim_end().to_owned(),
    };
    ensure!(!code.contains("```"), "{path} has ``` in it, which would end its code block");
    let inside = path.strip_prefix("content/").map_or_else(|| path.rsplit('/').next().unwrap_or(path), |inside| inside.splitn(3, '/').nth(2).unwrap_or(inside));
    // The Resources tab shows a file without the assets folder it's kept in.
    let title = ["assets/keyboard/", "assets/host/"].iter().find_map(|folder| inside.strip_prefix(folder)).unwrap_or(inside);
    Ok(format!("```{language} title={}\n{code}\n```", quoted(title)))
}

/// The top-level statement that starts with `from`, up to the `end` or bracket that closes it
fn statement(text: &str, from: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|line| line.starts_with(from))?;
    let mut end = start + 1;
    while end < lines.len() && (lines[end].trim().is_empty() || lines[end].starts_with(char::is_whitespace)) {
        end += 1;
    }
    let indented = lines[start + 1..end].iter().any(|line| !line.trim().is_empty());
    if indented && end < lines.len() && ["end", "}", ")"].iter().any(|closer| lines[end].starts_with(closer)) {
        end += 1;
    }
    Some(lines[start..end].join("\n").trim_end().to_owned())
}

/// The scripts in the editor's tab order; the app writes a package's other files, so the docs leave them out.
const EDITOR_TABS: [&str; 6] = ["canvas.slang", "effect.slang", "keyboard.luau", "config.luau", "host.luau", "bridge.luau"];

/// `<!-- package <folder> <picture> <file> -->`: the sample's picture beside its scripts, with `file` marked
fn package(from: &str, args: &str, repo: &impl Repo) -> Result<String> {
    let args: Vec<&str> = args.split_whitespace().collect();
    let [folder, picture, marked] = args.as_slice() else { bail!("a package line is `<!-- package <folder> <picture> <file> -->`") };
    let picture_path = format!("docs/pictures/{picture}");
    ensure!(repo.exists(&picture_path), "{picture_path} doesn't exist");
    let name = folder.rsplit('/').next().unwrap_or(folder);
    let files = repo.list(folder)?;
    let files: Vec<&str> = EDITOR_TABS.iter().copied().filter(|tab| files.iter().any(|file| file == tab)).collect();
    ensure!(files.contains(marked), "{folder} has no {marked} tab to mark");
    let up = "../".repeat(from.matches('/').count());
    let mut out = format!("<aside class=\"package\">\n<p class=\"package-label\">On the keyboard</p>\n\n![The {name} sample on the keyboard]({up}pictures/{picture})\n\n<pre class=\"package-files\">{name}/");
    for file in files {
        if file == *marked {
            write!(out, "\n<span class=\"marked\">{}</span>", escape(file))?;
        } else {
            write!(out, "\n{}", escape(file))?;
        }
    }
    out.push_str("</pre>\n</aside>");
    Ok(out)
}

/// The ids of the keys on the keyboard, then those that can only be sent.
fn key_ids() -> String {
    let list = |on_a_board: bool| KeyId::all().filter(|key| key.is_on_a_board() == on_a_board).map(|key| format!("`{key}`")).collect::<Vec<_>>().join(", ");
    let (on_a_board, only_sent) = (list(true), list(false));
    format!("| | Ids |\n| --- | --- |\n| On the keyboard | {on_a_board} |\n| Only for sending | {only_sent} |\n")
}

fn luau_library() -> String {
    let code = |names: &mut dyn Iterator<Item = String>| names.map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
    let mut out = format!("You can call {} anywhere.\n\n| Library | What's there |\n| --- | --- |\n", code(&mut FUNCTIONS.iter().map(|name| name.to_string())));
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
        "\nIn `config.luau` there's no {}. It runs again every time a value changes, and it has to declare the same options each time, so nothing in it can depend on the clock or on chance.\n\nNo script can use {}.",
        or_list(&missing_in_options.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>()),
        code(&mut REMOVED.iter().map(|name| name.to_string()))
    )
    .expect("writing to a String");
    out
}

fn and_list(items: &[String]) -> String {
    joined(items, "and")
}

fn or_list(items: &[String]) -> String {
    joined(items, "or")
}

fn joined(items: &[String], word: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {word} {last}", rest.join(", ")),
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

    const COMMON: &str = "-- shared

-- A GPU
export type Gpu = {
    -- Such as \"Mali-G52\"
    name: string?,
    -- Load, 0 to 100
    percent: number?,
    -- The keyboard only
    clock_mhz: number?,
    -- The PC only
    memory_used: number?,
    -- The PC only
    memory_total: number?,
}

-- The machine this runs on
declare system: {
    -- the GPU, or nil
    gpu: () -> Gpu?,
    -- seconds since it started
    uptime: () -> number,
}
";

    const OPTIONS_EVENT: &str = "-- keyboard options

-- What keyboard scripts share
declare extern type OptionsEvent with
    -- Called when an option changes
    on_options: (callback: (options: Current, changed: CurrentChanged) -> ()) -> ()
end
";

    const WIDGET: &str = "-- widget

-- The widget's table
declare extern type Widget extends OptionsEvent with
    -- Draws it, see drawing.d.luau
    on_draw: (callback: (ui: Ui) -> ()) -> ()
end

-- This script
declare script: Widget
";

    const DRAWING: &str = "-- drawing

-- Where things go
export type Placement = {
    -- shares the `spare` room
    grow: number?,
}

-- How text looks, at <x>
export type TextOptions = Placement & {
    -- in pixels, or \"fill\"
    font_size: (number | \"fill\")?,
}

-- What draws
declare extern type Ui with
    -- a line of `text<T>`
    function text(self, text: string, options: TextOptions?): ()
end
";

    static TEST_PAGES: &[Spec] = &[
        Spec { covers: &[("keyboard-options.d.luau", "OptionsEvent")], ..page(&super::KEYBOARD, "script", "script", &[("widget.d.luau", "script"), ("widget.d.luau", "Widget")]) },
        page(&super::KEYBOARD, "ui", "Ui", &[("drawing.d.luau", "Ui"), ("drawing.d.luau", "TextOptions"), ("drawing.d.luau", "Placement")]),
        page(&EVERYWHERE, "system", "system", &[("common.d.luau", "system"), ("common.d.luau", "Gpu")]),
    ];

    fn reference() -> Reference {
        Reference {
            files: vec![
                parse("common.d.luau", COMMON).unwrap(),
                parse("keyboard-options.d.luau", OPTIONS_EVENT).unwrap(),
                parse("widget.d.luau", WIDGET).unwrap(),
                parse("drawing.d.luau", DRAWING).unwrap(),
            ],
        }
    }

    struct FakeRepo;

    impl Repo for FakeRepo {
        fn read(&self, path: &str) -> Result<String> {
            Ok(format!("local seconds = false\r\n\r\nscript.on_draw(function(ui)\r\n    -- {path}\r\n    ui:text(\"hi\")\r\nend)\r\n\r\nscript.every(1, script.redraw)\r\n"))
        }

        fn list(&self, _folder: &str) -> Result<Vec<String>> {
            Ok(vec!["config.luau".into(), "keyboard.luau".into(), "assets/".into(), "manifest.json".into()])
        }

        fn exists(&self, path: &str) -> bool {
            path == "docs/pictures/clock.png"
        }
    }

    fn written(path: &str, text: &str) -> Vec<Page> {
        vec![Page { path: path.into(), text: text.into() }]
    }

    fn built(written: &[Page]) -> Result<Vec<Page>> {
        build(TEST_PAGES, &reference(), written, &FakeRepo)
    }

    fn page_text<'a>(pages: &'a [Page], path: &str) -> &'a str {
        &pages.iter().find(|page| page.path == path).unwrap().text
    }

    #[test]
    fn a_global_table_is_a_page_of_its_fields() {
        let pages = built(&[]).unwrap();
        let system = page_text(&pages, "reference/everywhere/system.md");
        assert!(system.starts_with("---\ntitle: \"system\"\ncode: true\nscripts: [\"widget\",\"key set\",\"layer\",\"controller\",\"effect\",\"shader effect\",\"canvas\",\"host.luau\",\"layer host.luau\"]\nsidebar:\n  order: 2\ntableOfContents:\n  maxHeadingLevel: 2\n---\n\nThe machine this runs on\n\n"), "{system}");
        assert!(system.contains("## system.uptime()\n\nseconds since it started\n\n```luau\nsystem.uptime(): number\n```\n"), "{system}");
    }

    #[test]
    fn a_type_a_function_gives_back_is_shown_under_it() {
        let pages = built(&written("guides/start.md", "See [Gpu](ref:Gpu) and [its name](ref:Gpu.name).\n")).unwrap();
        let system = page_text(&pages, "reference/everywhere/system.md");
        assert!(
            system.contains(concat!(
                "## system.gpu()\n\nthe GPU, or nil\n\n```luau\nsystem.gpu(): {\n",
                "    name: string?, percent: number?, clock_mhz: number?,\n",
                "    memory_used: number?, memory_total: number?\n}?\n```\n\n<div class=\"fields\">\n",
                "<div class=\"field\"><h4 id=\"gpu-name\"><span class=\"sr-only\">Gpu.</span>name</h4> <code>string?</code> <span>Such as &quot;Mali-G52&quot;</span></div>\n",
            )),
            "{system}"
        );
        assert!(!system.contains("## Gpu"), "{system}");
        assert_eq!(
            page_text(&pages, "guides/start.md"),
            "See [Gpu](../../reference/everywhere/system/#systemgpu) and [its name](../../reference/everywhere/system/#gpu-name).\n"
        );
    }

    #[test]
    fn a_script_table_is_shown_as_scripts_write_it() {
        let pages = built(&[]).unwrap();
        let script = page_text(&pages, "reference/keyboard/script.md");
        assert!(script.contains("---\n\nThis script\n\nThe widget's table\n\n## script.on_draw()\n\nDraws it, see [drawing.d.luau](../../../reference/keyboard/ui/)\n\n```luau link=\"0:30-32 ../../../reference/keyboard/ui/\"\nscript.on_draw(callback: (ui: Ui) -> ())\n```"), "{script}");
        assert!(script.contains("## script.on_options()\n\nCalled when an option changes"), "{script}");
    }

    #[test]
    fn a_type_of_fields_is_a_table() {
        let pages = built(&[]).unwrap();
        let ui = page_text(&pages, "reference/keyboard/ui.md");
        assert!(ui.contains("## Ui:text()\n\na line of `text<T>`\n\n```luau link=\"0:31-42 ../../../reference/keyboard/ui/#textoptions\"\nUi:text(text: string, options: TextOptions?)\n```"), "{ui}");
        assert!(
            ui.contains("## TextOptions\n\nHow text looks, at &lt;x>\n\n<div class=\"fields\">\n<div class=\"field\"><h4 id=\"textoptions-font_size\"><span class=\"sr-only\">TextOptions.</span>font_size</h4> <code>(number | &quot;fill&quot;)?</code> <span>in pixels, or &quot;fill&quot;</span></div>\n</div>\n\nIt takes [`Placement`](../../../reference/keyboard/ui/#placement)'s fields too."),
            "{ui}"
        );
        assert!(ui.contains("<span>shares the <code>spare</code> room</span>"), "{ui}");
    }

    #[test]
    fn links_name_an_item_or_a_page() {
        let pages = built(&written("guides/start.md", "See [text](ref:Ui:text), [it](ref:OptionsEvent.on_options), <a href=\"ref:TextOptions.font_size\">x</a> and [this](page:reference/keyboard/ui).\n")).unwrap();
        assert_eq!(
            page_text(&pages, "guides/start.md"),
            "See [text](../../reference/keyboard/ui/#uitext), [it](../../reference/keyboard/script/#scripton_options), <a href=\"../../reference/keyboard/ui/#textoptions-font_size\">x</a> and [this](../../reference/keyboard/ui/).\n"
        );
        for (text, problem) in [("[x](ref:Ui:nothing)", "no item is called Ui:nothing"), ("[x](page:guides/none)", "no page is at guides/none")] {
            let error = built(&written("index.md", text)).unwrap_err();
            assert_eq!(format!("{:#}", error), format!("in docs/index.md: {problem}"));
        }
    }

    #[test]
    fn an_item_no_page_shows_is_an_error() {
        let mut reference = reference();
        reference.files.push(parse("host.d.luau", "-- host\n\n-- what's playing\ndeclare media: number\n").unwrap());
        let error = build(TEST_PAGES, &reference, &[], &FakeRepo).unwrap_err();
        assert!(format!("{error:#}").ends_with("site.rs:\nhost.d.luau: media"), "{error:#}");
    }

    #[test]
    fn a_change_to_any_sample_builds_the_docs_again() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let workflow = std::fs::read_to_string(repo.join(".github/workflows/docs.yml")).unwrap();
        let watched: Vec<&str> = workflow.lines().filter_map(|line| line.trim().strip_prefix("- ")?.strip_suffix("**")).collect();
        let guides = std::fs::read_dir(repo.join("docs/guides")).unwrap().map(|guide| std::fs::read_to_string(guide.unwrap().path()).unwrap());
        for guide in guides {
            let shown = guide.lines().filter_map(|line| line.trim().strip_prefix("<!-- sample ").or_else(|| line.trim().strip_prefix("<!-- package ")));
            for path in shown.filter_map(|rest| rest.split(' ').next()) {
                assert!(watched.iter().any(|folder| path.starts_with(folder)), "docs.yml doesn't run when {path} changes");
            }
        }
    }

    #[test]
    fn samples_and_packages_are_filled_in() {
        let pages = built(&written("guides/clock.md", "<!-- sample content/widgets/clock/keyboard.luau script.on_draw -->\n<!-- sample content/widgets/clock/keyboard.luau script.every -->\n<!-- package content/widgets/clock clock.png keyboard.luau -->\n<!-- luau -->\n")).unwrap();
        let clock = page_text(&pages, "guides/clock.md");
        assert!(clock.starts_with("```luau title=\"keyboard.luau\"\nscript.on_draw(function(ui)\n    -- content/widgets/clock/keyboard.luau\n    ui:text(\"hi\")\nend)\n```\n```luau title=\"keyboard.luau\"\nscript.every(1, script.redraw)\n```\n"), "{clock}");
        assert!(clock.contains("![The clock sample on the keyboard](../pictures/clock.png)\n\n<pre class=\"package-files\">clock/\n<span class=\"marked\">keyboard.luau</span>\nconfig.luau</pre>\n</aside>"), "{clock}");
        assert!(clock.contains("| `math` | `abs`, "), "{clock}");
        assert!(clock.contains("In `config.luau` there's no `math.random`, `math.randomseed` or `os`."), "{clock}");
        assert!(built(&written("index.md", "<!-- sample content/x.png -->\n")).is_err());
        assert!(built(&written("index.md", "<!-- sample content/x.luau nothing -->\n")).is_err());
        assert!(built(&written("index.md", "<!-- package content/widgets/clock none.png keyboard.luau -->\n")).is_err());
    }

    #[test]
    fn a_resource_sample_is_titled_as_the_resources_tab_shows_it() {
        let titled = sample("content/effects/sparkle/assets/keyboard/sparkle.sprite.json", "{}", None).unwrap();
        assert!(titled.starts_with("```json title=\"sparkle.sprite.json\"\n"), "{titled}");
    }

    #[test]
    fn a_covered_parent_type_adds_no_scripts_to_a_page() {
        let pages = built(&[]).unwrap();
        assert!(page_text(&pages, "reference/keyboard/script.md").contains("\nscripts: [\"widget\"]\n"));
    }

    #[test]
    fn only_a_page_called_index_is_its_folder() {
        assert_eq!([url("index.md"), url("guides/index.md"), url("guides/reindex.md")], ["", "guides/", "guides/reindex/"]);
    }

    #[test]
    fn code_blocks_in_a_page_are_left_as_written() {
        let text = "```md\n[x](ref:Nothing) <!-- sample content/x.luau -->\n```\n";
        assert_eq!(page_text(&built(&written("guides/start.md", text)).unwrap(), "guides/start.md"), text);
    }

    #[test]
    fn a_package_line_marks_a_tab_the_package_has() {
        let error = built(&written("index.md", "<!-- package content/widgets/clock clock.png keybord.luau -->\n")).unwrap_err();
        assert_eq!(format!("{error:#}"), "in docs/index.md: content/widgets/clock has no keybord.luau tab to mark");
    }

    #[test]
    fn only_names_where_a_type_goes_can_link() {
        let names = |line: &'static str| type_names(line).into_iter().map(|name| &line[name]).collect::<Vec<_>>();
        assert_eq!(names("net.get(url: string): Response"), ["string", "Response"]);
        assert_eq!(names("Ui:clip(draw: (ui: Ui) -> ())"), ["Ui"]);
        assert_eq!(names("type Track = { title: string, kind: \"Track\" | 'Ad', next: Track? }"), ["string", "Track"]);
        assert_eq!(names("option: ((key: string, field: Field) -> OptionHandle)"), ["string", "Field", "OptionHandle"]);
    }

    #[test]
    fn repeated_headings_get_numbered_anchors() {
        let mut anchors = Anchors::default();
        assert_eq!([anchors.add("Ui:text()"), anchors.add("script.on_draw()"), anchors.add("Ui:text()")], ["uitext", "scripton_draw", "uitext-1"]);
    }

    struct RepoFolder<'a>(&'a Path);

    impl Repo for RepoFolder<'_> {
        fn read(&self, path: &str) -> Result<String> {
            Ok(std::fs::read_to_string(self.0.join(path))?)
        }

        fn list(&self, folder: &str) -> Result<Vec<String>> {
            Ok(std::fs::read_dir(self.0.join(folder))?.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect())
        }

        fn exists(&self, path: &str) -> bool {
            self.0.join(path).exists()
        }
    }

    #[test]
    fn the_repos_docs_build() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let reference = Reference::read(&root.join("crates/glassdeck-luau/types")).unwrap();
        let written = crate::written_pages(&root.join("docs")).unwrap();
        assert!(!written.is_empty());
        let pages = pages(&reference, &written, &RepoFolder(&root)).unwrap();
        for spec in PAGES {
            assert!(pages.iter().any(|page| page.path == spec.path()));
        }
    }
}
