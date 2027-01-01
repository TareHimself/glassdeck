//! The active theme: what the app last pushed, checked against the installed packages, and kept in
//! `theme.json` so glassdeckd restores it at login without the app.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use anyhow::{Context, Result};
use glassdeck_api::{StackEntry, THEME_FORMAT_VERSION, Theme, ThemeStacks};
use glassdeck_key_layers::Stacks;
use glassdeck_key_layers::doc::{DeclaredKeys, KeyLayersDoc, SentLayer};
use glassdeck_luau::placement::{Placement, PlacedWidget, check_widgets};
use glassdeck_package::{Content, Deck, Kind, PackageError, PackageType, QualifiedId};
use glassdeck_proto::{BUILT_IN_BACKGROUND, BUILT_IN_EFFECT, RunsOn, WidgetSlot};
use serde_json::{Map, Value as Json};

use crate::active::{ActivePackages, AppliedCopy};
use crate::error::{bad_request, broken_package};
use crate::streams::StreamName;

/// Chosen values by option path, as a theme entry stores them.
pub type Chosen = Map<String, Json>;

/// An installed package, and when its file was written, so a rewrite counts as a new version.
pub struct Installed {
    pub package: Deck,
    pub modified: SystemTime,
}

/// Every package glassdeckd holds a copy of.
#[derive(Default)]
pub struct Packages {
    pub installed: HashMap<QualifiedId, Installed>,
    /// Why each of the rest doesn't open, by the id it's named for
    pub unreadable: BTreeMap<String, anyhow::Error>,
}

pub fn packages(folder: &Path) -> Result<Packages> {
    let mut packages = Packages::default();
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(packages),
        Err(e) => return Err(e).with_context(|| format!("reading {}", folder.display())),
    };
    for entry in entries {
        let path = entry?.path();
        if !Deck::is_file(&path) {
            continue;
        }
        let opened = fs::metadata(&path)
            .and_then(|m| m.modified())
            .map_err(anyhow::Error::from)
            .and_then(|modified| Ok(Installed { package: Deck::open(&path)?, modified }));
        match opened {
            Ok(installed) => {
                packages.installed.insert(installed.package.id().clone(), installed);
            }
            Err(e) => {
                let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                packages.unreadable.insert(id, e);
            }
        }
    }
    Ok(packages)
}

/// A secret's value lives in the OS's secret store, so a pushed theme that holds one is refused
/// before it reaches `theme.json`. A package whose `config.luau` fails is let through, as its
/// host side reports that when it starts.
pub fn refuse_secret_values(theme: &ActiveTheme, packages: &HashMap<QualifiedId, Installed>) -> Result<()> {
    for entry in theme.entries().filter(|entry| !entry.options.is_empty()) {
        let Some(installed) = packages.get(&entry.package) else { continue };
        let Some(source) = installed.package.options_script()? else { continue };
        let Ok(panel) = glassdeck_luau::options::OptionsScript::new(&source).first_pass() else { continue };
        if let Some(path) = entry.options.keys().find(|path| panel.is_secret(path)) {
            return Err(bad_request(format!("{}'s {path} is a secret, so a theme can't hold its value", entry.package)));
        }
    }
    Ok(())
}

/// The packages that open. The rest are reported and left out.
pub fn installed(folder: &Path) -> Result<HashMap<QualifiedId, Installed>> {
    let Packages { installed, unreadable } = packages(folder)?;
    for e in unreadable.values() {
        eprintln!("error: {e:#}");
    }
    Ok(installed)
}

/// A theme entry that's checked: which package, and what the user chose for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub package: QualifiedId,
    pub options: Chosen,
}

/// A theme that checks out against the installed packages.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveTheme {
    pub background: Entry,
    /// Where the background is drawn: the host only ever draws a canvas
    pub runs_on: RunsOn,
    pub stream: Option<StreamName>,
    pub widgets: Vec<(Placement, Entry)>,
    pub effect: Option<Entry>,
    /// Turns the Controlled layers on and off; it has no options
    pub controller: Option<Entry>,
    /// The layers the stacks use, the stacks, and what the key sets they use declare, as the keyboard is sent them
    pub key_layers: KeyLayersDoc,
}

impl ActiveTheme {
    /// The built-in gradient and key effect and no widgets, which need no packages.
    pub fn starting() -> Self {
        let package = QualifiedId::parse(BUILT_IN_BACKGROUND).expect("the built-in background's id is qualified");
        let effect = QualifiedId::parse(BUILT_IN_EFFECT).expect("the built-in effect's id is qualified");
        Self {
            background: Entry { package, options: Chosen::new() },
            runs_on: RunsOn::Keyboard,
            stream: None,
            widgets: Vec::new(),
            effect: Some(Entry { package: effect, options: Chosen::new() }),
            controller: None,
            key_layers: KeyLayersDoc::default(),
        }
    }

    /// Parses `theme` at the edge: ids, the stream name, a background that's a background, a widget
    /// layout the keyboard will accept, an effect that's a key effect, and stacks whose layers check out.
    pub fn check(theme: &Theme, packages: &HashMap<QualifiedId, Installed>) -> Result<Self> {
        if theme.format != THEME_FORMAT_VERSION {
            return Err(bad_request(format!("the theme has format {}, but this build reads format {THEME_FORMAT_VERSION}", theme.format)));
        }
        let background = held_entry(&theme.background.package, PackageType::Background, packages)?;
        let runs_on = match theme.background.runs_on {
            glassdeck_api::RunsOn::Keyboard => RunsOn::Keyboard,
            glassdeck_api::RunsOn::Host => RunsOn::Host,
        };
        let canvas = packages.get(&background).is_some_and(|i| matches!(i.package.manifest().kind, Kind::Background(Content::Canvas(_))));
        if runs_on == RunsOn::Host && !canvas {
            return Err(broken_package(background.as_str(), format!("{background} must run on the keyboard, because it isn't a canvas")));
        }
        let stream = theme.stream.as_deref().map(StreamName::parse).transpose().map_err(|e| bad_request(format!("{e:#}")))?;
        let mut widgets = Vec::with_capacity(theme.widgets.len());
        for widget in &theme.widgets {
            let placement = Placement { x: widget.x, y: widget.y, w: widget.w, h: widget.h };
            let package = QualifiedId::parse(&widget.package).map_err(|e| bad_request(format!("{e:#}")))?;
            widgets.push((placement, Entry { package, options: widget.options.clone() }));
        }
        let layout: Vec<PlacedWidget> = widgets.iter().map(|(placement, e)| PlacedWidget { package: e.package.clone(), placement: *placement }).collect();
        check_widgets(&layout, |id| packages.get(id).and_then(|i| i.package.manifest().widget().copied()))
            .map_err(|e| bad_request(format!("{e:#}")))?;
        let effect = match &theme.effect {
            Some(effect) => Some(Entry { package: held_entry(&effect.package, PackageType::Effect, packages)?, options: effect.options.clone() }),
            None => None,
        };
        let controller = match &theme.stacks.controller {
            Some(controller) => Some(Entry { package: held_entry(controller, PackageType::Controller, packages)?, options: Chosen::new() }),
            None => None,
        };
        let key_layers = key_layers(&theme.stacks, packages)?;
        Ok(Self { background: Entry { package: background, options: theme.background.options.clone() }, runs_on, stream, widgets, effect, controller, key_layers })
    }

    /// The background, then the widgets in order, then the key effect, then the controller.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        std::iter::once(&self.background).chain(self.widgets.iter().map(|(_, entry)| entry)).chain(&self.effect).chain(&self.controller)
    }

    /// The key effect's id for the Link, or none.
    pub fn effect_name(&self) -> Option<String> {
        self.effect.as_ref().map(|effect| effect.package.to_string())
    }

    /// The ids of every package the theme uses, the built-in background and effect aside, with its layers and the key sets they use.
    pub fn package_ids(&self) -> BTreeSet<QualifiedId> {
        let KeyLayersDoc { layers, key_sets, .. } = &self.key_layers;
        let layered = layers.keys().chain(key_sets.keys()).map(|id| QualifiedId::parse(id).expect("checked when the theme was"));
        self.entries().map(|entry| &entry.package).filter(|id| !is_built_in(id)).cloned().chain(layered).collect()
    }

    /// The layout as the Link carries it.
    pub fn slots(&self) -> Vec<WidgetSlot> {
        self.widgets
            .iter()
            .map(|(p, entry)| WidgetSlot {
                package: entry.package.to_string(),
                x: to_u16(p.x),
                y: to_u16(p.y),
                w: to_u16(p.w),
                h: to_u16(p.h),
            })
            .collect()
    }
}

/// The last theme pushed.
#[expect(clippy::large_enum_variant, reason = "there's one, for the life of the process")]
pub enum Current {
    /// What the keyboard is kept up to date with
    Shown { theme: Theme, active: ActiveTheme },
    /// Its packages can't be used as they are now, such as after an update. Nothing of it runs, and the
    /// keyboard is left as it is, until a theme is pushed.
    Unusable { theme: Theme, problem: String },
}

impl Current {
    /// The theme kept from last time, whether or not it can be shown: it's the user's only copy. A layer
    /// that can't be used any more is only left out of what's shown.
    pub fn restored(theme: Theme, packages: &Packages, held: &ActivePackages) -> Self {
        let usable = with_usable_layers(&theme, &packages.installed);
        match ActiveTheme::check(&usable, &packages.installed) {
            Ok(active) => match boards_problem(&active, held) {
                None => Self::Shown { theme, active },
                Some(problem) => Self::Unusable { theme, problem },
            },
            Err(e) => {
                let problem = unreadable_in(&theme, packages).unwrap_or_else(|| format!("{e:#}"));
                Self::Unusable { theme, problem }
            }
        }
    }

    pub fn theme(&self) -> &Theme {
        match self {
            Self::Shown { theme, .. } | Self::Unusable { theme, .. } => theme,
        }
    }

    pub fn active(&self) -> Option<&ActiveTheme> {
        match self {
            Self::Shown { active, .. } => Some(active),
            Self::Unusable { .. } => None,
        }
    }

    /// Which copy of each of its packages is applied. None are if it can't be shown.
    pub fn applied(&self, held: &ActivePackages) -> BTreeMap<QualifiedId, AppliedCopy> {
        self.active().map(|active| held.copies(&active.package_ids())).unwrap_or_default()
    }

    pub fn problem(&self) -> Option<&str> {
        match self {
            Self::Shown { .. } => None,
            Self::Unusable { problem, .. } => Some(problem),
        }
    }
}

/// `theme` without the layers that can't be used as they are now, such as after an update. Their keys show
/// their own labels until a theme is pushed.
fn with_usable_layers(theme: &Theme, packages: &HashMap<QualifiedId, Installed>) -> Theme {
    let ThemeStacks { base, fn_, controller } = &theme.stacks;
    let named: BTreeMap<&str, &StackEntry> = base.iter().chain(fn_).map(|entry| (entry.layer.0.as_str(), entry)).collect();
    let mut left_out = BTreeSet::new();
    for (id, entry) in named {
        let alone = ThemeStacks { base: vec![entry.clone()], fn_: Vec::new(), controller: None };
        if let Err(e) = key_layers(&alone, packages) {
            eprintln!("error: {id} isn't used until it's applied again: {e:#}");
            left_out.insert(id);
        }
    }
    let usable = |stack: &[StackEntry]| stack.iter().filter(|entry| !left_out.contains(entry.layer.0.as_str())).cloned().collect();
    Theme { stacks: ThemeStacks { base: usable(base), fn_: usable(fn_), controller: controller.clone() }, ..theme.clone() }
}

/// The packages `theme` names, before they're checked: its background, widgets, key effect and controller.
fn named_in(theme: &Theme) -> BTreeSet<&str> {
    let widgets = theme.widgets.iter().map(|w| w.package.as_str());
    let effect = theme.effect.as_ref().map(|e| e.package.as_str());
    std::iter::once(theme.background.package.as_str()).chain(widgets).chain(effect).chain(theme.stacks.controller.as_deref()).collect()
}

/// Why the theme's packages don't open. None if they all do.
fn unreadable_in(theme: &Theme, packages: &Packages) -> Option<String> {
    by_reason(named_in(theme).into_iter().filter_map(|id| Some((id.to_owned(), reason_of(packages.unreadable.get(id)?)))))
}

/// Without the file's path, which has the id, so packages with the same problem are named together.
fn reason_of(error: &anyhow::Error) -> String {
    error.downcast_ref::<PackageError>().map_or_else(|| error.root_cause().to_string(), |e| e.problem.to_string())
}

/// Built-in packages need no `.deck`.
fn is_built_in(id: &QualifiedId) -> bool {
    [BUILT_IN_BACKGROUND, BUILT_IN_EFFECT].contains(&id.as_str())
}

/// Parses a theme entry's id: a `wanted` package that's built in or held.
fn held_entry(text: &str, wanted: PackageType, packages: &HashMap<QualifiedId, Installed>) -> Result<QualifiedId> {
    let package = QualifiedId::parse(text).map_err(|e| bad_request(format!("{e:#}")))?;
    if package.package_type() != wanted {
        return Err(broken_package(text, format!("{package} is {}, not {}", a_kind_of(package.package_type()), a_kind_of(wanted))));
    }
    if !is_built_in(&package) && !packages.contains_key(&package) {
        return Err(broken_package(text, format!("glassdeckd doesn't have {package}; push its .deck with the theme")));
    }
    Ok(package)
}

fn a_kind_of(package_type: PackageType) -> &'static str {
    match package_type {
        PackageType::Background => "a background",
        PackageType::Widget => "a widget",
        PackageType::Effect => "a key effect",
        PackageType::KeySet => "a key set",
        PackageType::Controller => "a controller",
        PackageType::Layer => "a layer",
    }
}

/// Why the keyboard can't be given the theme's packages. None if it can.
fn boards_problem(active: &ActiveTheme, held: &ActivePackages) -> Option<String> {
    by_reason(active.package_ids().into_iter().filter_map(|id| {
        let problem = held.check_board(&id).err()?;
        Some((id.to_string(), problem.root_cause().to_string()))
    }))
}

/// Each reason, after the packages it's for. None if there are none.
fn by_reason(problems: impl Iterator<Item = (String, String)>) -> Option<String> {
    let mut reasons: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, reason) in problems {
        reasons.entry(reason).or_default().push(id);
    }
    let problems: Vec<String> = reasons.into_iter().map(|(reason, ids)| format!("{}: {reason}", ids.join(", "))).collect();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The layers `stacks` use, with the stacks and the keys of the key sets they use, once they check out.
fn key_layers(stacks: &ThemeStacks, packages: &HashMap<QualifiedId, Installed>) -> Result<KeyLayersDoc> {
    let stacks_controller = &stacks.controller;
    let stacks = Stacks { base: stacks.base.clone(), fn_: stacks.fn_.clone() };
    let used: BTreeSet<&String> = stacks.base.iter().chain(&stacks.fn_).map(|e| &e.layer.0).collect();
    let layers = used
        .into_iter()
        .map(|id| Ok((id.clone(), held_layer(id, packages)?)))
        .collect::<Result<_>>()?;
    let mut doc = KeyLayersDoc { layers, stacks, key_sets: BTreeMap::new(), controller: stacks_controller.clone() };
    let sets: BTreeSet<&String> = doc.layers.values().flat_map(|layer| layer.details.sets().keys()).collect();
    let key_sets = sets.into_iter().map(|set| Ok((set.clone(), declared_keys(set, packages)?))).collect::<Result<_>>()?;
    doc.key_sets = key_sets;
    doc.check().map_err(|e| e.layer().map_or_else(|| bad_request(&e), |layer| broken_package(layer, &e)))?;
    Ok(doc)
}

fn held_layer(id: &str, packages: &HashMap<QualifiedId, Installed>) -> Result<SentLayer> {
    let id = held_entry(id, PackageType::Layer, packages)?;
    let manifest = packages[&id].package.manifest();
    let Kind::Layer(details) = &manifest.kind else { unreachable!("a layer's id is a layer's") };
    let scripted = opened(&packages[&id])?.runs_a_script()?;
    Ok(SentLayer { title: manifest.title.clone(), details: details.clone(), scripted })
}

fn opened(held: &Installed) -> Result<Deck> {
    let path = held.package.path().with_context(|| format!("{} has no file", held.package.id()))?;
    Ok(Deck::open(path)?)
}

/// What a held key set's script declares, from its first run.
fn declared_keys(set: &str, packages: &HashMap<QualifiedId, Installed>) -> Result<DeclaredKeys> {
    let id = held_entry(set, PackageType::KeySet, packages)?;
    let deck = Rc::new(opened(&packages[&id])?);
    glassdeck_widget::key_set::declare(&deck).map_err(|e| broken_package(set, format!("{id}'s keyboard.luau: {e:#}")))
}

/// Placements are checked to fit the 1920x1080 panel, so they always fit a u16.
fn to_u16(n: u32) -> u16 {
    u16::try_from(n).expect("checked placements fit the panel")
}

/// The theme kept from last time, or the starting one on a fresh install.
pub fn load(path: &Path) -> Result<Theme> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT)),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

pub fn save(path: &Path, theme: &Theme) -> Result<()> {
    Ok(glassdeck_paths::write_atomically(path, &serde_json::to_vec_pretty(theme)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_api::{ThemeBackground, ThemeEffect, ThemeWidget};

    /// A layer called `name` with one sub-layer that has `slots`, packed as a push brings it.
    fn layer(scratch: &Scratch, name: &str, sets: &str, slots: &str) -> (QualifiedId, Installed) {
        let details = format!(r#"{{ "format": 1, "sets": {sets}, "sub_layers": [ {{ "name": "main", "type": "fixed", "on_by_default": true, "slots": {slots} }} ] }}"#);
        packed(scratch, "layer", name, &details, &[])
    }

    fn packed(scratch: &Scratch, package_type: &str, name: &str, details: &str, scripts: &[(&str, &str)]) -> (QualifiedId, Installed) {
        let id = QualifiedId::parse(&format!("{package_type}.local.user.{name}")).unwrap();
        let source = scratch.0.join(name);
        let _ = fs::remove_dir_all(&source);
        fs::create_dir_all(&source).unwrap();
        let manifest = format!(r#"{{ "format": 1, "api": "0.3.0", "id": "local.user.{name}", "title": "{name}", "version": "1.0.0", "type": "{package_type}", "details": {details} }}"#);
        fs::write(source.join("manifest.json"), manifest).unwrap();
        for (script, text) in scripts {
            fs::write(source.join(script), text).unwrap();
        }
        let path = scratch.0.join(Deck::file_name(&id));
        (id, Installed { package: glassdeck_package::pack_folder(&source, &path).unwrap(), modified: SystemTime::now() })
    }

    fn entry(id: &str) -> StackEntry {
        StackEntry { layer: glassdeck_api::LayerId(id.into()), priority: glassdeck_api::LayerPriority::Normal, controlled: false }
    }

    #[test]
    fn the_stacks_layers_must_come_with_the_theme_and_check_out() {
        let (scratch, _) = none_held("layers");
        let mut theme = Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT);
        let music = "layer.local.user.music";
        let on_top = StackEntry { priority: glassdeck_api::LayerPriority::High, controlled: true, ..entry(music) };
        theme.stacks = ThemeStacks { base: vec![on_top.clone()], fn_: vec![on_top], controller: None };
        let refused = format!("{:#}", ActiveTheme::check(&theme, &HashMap::new()).unwrap_err());
        assert!(refused.contains("glassdeckd doesn't have layer.local.user.music"), "{refused}");

        let packages = HashMap::from([layer(&scratch, "music", "{}", "{}"), layer(&scratch, "unused", "{}", "{}")]);
        let active = ActiveTheme::check(&theme, &packages).unwrap();
        assert_eq!(active.key_layers.layers.keys().collect::<Vec<_>>(), [music], "only what the stacks use is kept");
        assert_eq!(active.key_layers.layers[music].title, "music");
        assert_eq!(active.key_layers.stacks.base[0].priority, glassdeck_api::LayerPriority::High);
        assert!(active.key_layers.stacks.fn_[0].controlled);
        assert_eq!(active.package_ids().iter().map(QualifiedId::as_str).collect::<Vec<_>>(), [music], "the keyboard gets its package too");

        theme.stacks.base[0].layer.0 = "music".into();
        assert!(ActiveTheme::check(&theme, &packages).is_err(), "an old layer's name isn't a package");
    }

    #[test]
    fn a_layers_key_set_must_be_held_and_declare_the_keys_it_places() {
        let (scratch, _) = none_held("key-set");
        let set = "key_set.local.user.test";
        let placing = |key: &str| layer(&scratch, "keys", &format!(r#"{{ "{set}": {{}} }}"#), &format!(r#"{{ "F8": {{ "set": "{set}", "id": "{key}", "type": "action" }} }}"#));
        let mut theme = Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT);
        theme.stacks.base = vec![entry("layer.local.user.keys")];

        let refused = format!("{:#}", ActiveTheme::check(&theme, &HashMap::from([placing("play")])).unwrap_err());
        assert!(refused.contains(&format!("glassdeckd doesn't have {set}")), "{refused}");

        let held = || packed(&scratch, "key_set", "test", r#"{ "format": 1 }"#, &[("config.luau", r#"action("play", "Play", { prevents_default = true })"#)]);
        let active = ActiveTheme::check(&theme, &HashMap::from([placing("play"), held()])).unwrap();
        assert_eq!(active.key_layers.key_sets[set]["play"].title(), "Play");
        assert_eq!(active.package_ids().iter().map(QualifiedId::as_str).collect::<Vec<_>>(), [set, "layer.local.user.keys"], "both go to the keyboard");

        let refused = format!("{:#}", ActiveTheme::check(&theme, &HashMap::from([placing("pause"), held()])).unwrap_err());
        assert!(refused.contains("pause"), "{refused}");
    }

    #[test]
    fn the_controller_must_be_a_held_controller_and_goes_to_the_keyboard_with_the_layers() {
        let (scratch, _) = none_held("controller");
        let id = "controller.local.user.keys";
        let mut theme = Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT);
        theme.stacks.controller = Some(id.into());

        let refused = format!("{:#}", ActiveTheme::check(&theme, &HashMap::new()).unwrap_err());
        assert!(refused.contains("glassdeckd doesn't have"), "{refused}");
        theme.stacks.controller = Some("widget.local.user.keys".into());
        let refused = format!("{:#}", ActiveTheme::check(&theme, &HashMap::new()).unwrap_err());
        assert!(refused.contains("is a widget, not a controller"), "{refused}");

        theme.stacks.controller = Some(id.into());
        let packages = HashMap::from([packed(&scratch, "controller", "keys", r#"{ "format": 1 }"#, &[("keyboard.luau", "layers.controlled.Music:set_active(true)")])]);
        let active = ActiveTheme::check(&theme, &packages).unwrap();
        assert_eq!(active.key_layers.controller.as_deref(), Some(id));
        assert_eq!(active.package_ids().iter().map(QualifiedId::as_str).collect::<Vec<_>>(), [id]);
    }

    #[test]
    fn a_themes_effect_must_be_a_held_key_effect_or_the_ring() {
        let packages = HashMap::new();
        let mut theme = Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT);
        let active = ActiveTheme::check(&theme, &packages).unwrap();
        assert_eq!(active.effect_name().as_deref(), Some(BUILT_IN_EFFECT));
        assert!(active.package_ids().is_empty(), "the ring is built in");
        for (package, why) in [("effect.local.user.sparkle", "glassdeckd doesn't have"), ("widget.local.user.clock", "is a widget, not a key effect")] {
            theme.effect = Some(ThemeEffect { package: package.into(), options: Map::new() });
            assert!(format!("{:?}", ActiveTheme::check(&theme, &packages).expect_err("refused")).contains(why), "{package}");
        }
        theme.effect = None;
        assert_eq!(ActiveTheme::check(&theme, &packages).unwrap().effect_name(), None);
    }

    #[test]
    fn a_theme_must_name_installed_packages_of_the_right_type() {
        let packages = HashMap::new();
        let starting = Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT);
        let active = ActiveTheme::check(&starting, &packages).unwrap();
        assert_eq!(active.background.package.as_str(), BUILT_IN_BACKGROUND);
        assert!(active.slots().is_empty());

        let background = |package: &str, runs_on| ThemeBackground { package: package.into(), options: Map::new(), runs_on };
        let missing = Theme { background: background("background.local.converted.nope", glassdeck_api::RunsOn::Keyboard), ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&missing, &packages).unwrap_err()).contains("glassdeckd doesn't have"));
        let widget = ThemeWidget { package: "widget.local.user.clock".into(), x: 0, y: 0, w: 8, h: 8, options: Map::new() };
        let unknown_widget = Theme { widgets: vec![widget], ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&unknown_widget, &packages).unwrap_err()).contains("no widget"));
        let widget_as_background = Theme { background: background("widget.local.user.clock", glassdeck_api::RunsOn::Keyboard), ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&widget_as_background, &packages).unwrap_err()).contains("not a background"));
        let gradient_on_the_host = Theme { background: background(BUILT_IN_BACKGROUND, glassdeck_api::RunsOn::Host), ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&gradient_on_the_host, &packages).unwrap_err()).contains("isn't a canvas"));
        let bad_stream = Theme { stream: Some("Big Screen".into()), ..starting };
        assert!(ActiveTheme::check(&bad_stream, &packages).is_err());
    }

    #[test]
    fn a_theme_that_cant_be_shown_is_kept_with_the_reason() {
        let (clock, weather) = ("widget.local.user.clock", "widget.local.user.weather");
        let widget = |package: &str, x| ThemeWidget { package: package.into(), x, y: 0, w: 64, h: 32, options: Map::new() };
        let theme = Theme { widgets: vec![widget(weather, 0), widget(clock, 64)], ..Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT) };

        let held = none_held("kept");
        let missing = Current::restored(theme.clone(), &Packages::default(), &held.1);
        assert_eq!((missing.theme(), missing.active()), (&theme, None));
        assert!(missing.problem().unwrap().contains("no widget"), "{:?}", missing.problem());

        let folder = std::env::temp_dir().join(format!("glassdeckd-unusable-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for id in [clock, weather, "widget.local.user.unused"] {
            fs::write(folder.join(format!("{id}.deck")), "not a package").unwrap();
        }
        let packages = packages(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(packages.unreadable.len(), 3);
        let unreadable = Current::restored(theme.clone(), &packages, &held.1);
        assert_eq!((unreadable.theme(), unreadable.active()), (&theme, None));
        let problem = unreadable.problem().unwrap();
        let reason = problem.strip_prefix(&format!("{clock}, {weather}: ")).expect(problem);
        assert!(!reason.contains("widget.") && !reason.contains("; "), "{problem}");
    }

    #[test]
    fn an_unreadable_key_effect_is_named_with_its_reason() {
        let sparkle = "effect.local.user.sparkle";
        let theme = Theme { effect: Some(ThemeEffect { package: sparkle.into(), options: Map::new() }), ..Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT) };
        let folder = std::env::temp_dir().join(format!("glassdeckd-unreadable-effect-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{sparkle}.deck")), "not a package").unwrap();
        let packages = packages(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let current = Current::restored(theme, &packages, &none_held("unreadable-effect").1);
        assert!(current.problem().unwrap().starts_with(&format!("{sparkle}: ")), "{:?}", current.problem());
    }

    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn none_held(name: &str) -> (Scratch, ActivePackages) {
        let folder = std::env::temp_dir().join(format!("glassdeckd-held-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        (Scratch(folder.clone()), ActivePackages::open(folder.join("active")).unwrap())
    }

    #[test]
    fn a_theme_whose_board_cant_be_used_is_kept_with_the_reason() {
        let (scratch, mut held) = none_held("boards");
        let clock = "widget.local.user.clock";
        let id = QualifiedId::parse(clock).unwrap();
        let pushed = crate::active::tests::widget(&scratch.0, "clock", "return 1");
        held.take_in(&id, &pushed).unwrap();
        let widget = ThemeWidget { package: clock.into(), x: 0, y: 0, w: 64, h: 32, options: Map::new() };
        let theme = Theme { widgets: vec![widget], ..Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT) };
        let restored = |held: &ActivePackages| Current::restored(theme.clone(), &packages(held.folder()).unwrap(), held);
        assert!(restored(&held).active().is_some());

        let (board, _) = held.board(&id).unwrap();
        for damaged in [Some("not a package"), None] {
            match damaged {
                Some(text) => fs::write(&board, text).unwrap(),
                None => fs::remove_file(&board).unwrap(),
            }
            let current = restored(&held);
            assert_eq!((current.theme(), current.active()), (&theme, None));
            assert!(current.problem().unwrap().starts_with(&format!("{clock}: ")), "{:?}", current.problem());
        }

        held.take_in(&id, &pushed).unwrap();
        assert!(restored(&held).active().is_some());
        fs::remove_file(held.folder().join("packages.json")).unwrap();
        let unrecorded = restored(&ActivePackages::open(held.folder().to_owned()).unwrap());
        assert!(unrecorded.problem().unwrap().contains("has no board"), "{:?}", unrecorded.problem());
    }

    #[test]
    fn a_layer_that_cant_be_used_any_more_leaves_the_rest_of_the_theme_running() {
        let (scratch, mut held) = none_held("old-layer");
        let (music, no_set) = ("layer.local.user.music", "layer.local.user.no-set");
        let mut theme = Theme { stream: Some("monitor".into()), ..Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT) };
        theme.stacks = ThemeStacks { base: vec![entry("an-old-id"), entry(music), entry(no_set)], fn_: vec![entry("an-old-id")], controller: None };
        let installed = HashMap::from([layer(&scratch, "music", "{}", "{}"), layer(&scratch, "no-set", r#"{ "key_set.local.user.gone": {} }"#, "{}")]);
        let (deck, board) = (scratch.0.join(format!("{music}.deck")), scratch.0.join(format!("{music}.board")));
        installed[&QualifiedId::parse(music).unwrap()].package.write_board(&board, glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
        let path = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
        held.take_in(&QualifiedId::parse(music).unwrap(), &glassdeck_api::PushedPackage { deck: path(deck), board: path(board) }).unwrap();
        let current = Current::restored(theme.clone(), &Packages { installed, ..Packages::default() }, &held);
        assert_eq!((current.theme(), current.problem()), (&theme, None), "the user's own theme is kept whole");
        let active = current.active().unwrap();
        assert!(active.stream.is_some());
        assert_eq!((active.key_layers.stacks.base.clone(), active.key_layers.stacks.fn_.clone()), (vec![entry(music)], vec![]));
        assert_eq!(active.package_ids().iter().map(QualifiedId::as_str).collect::<Vec<_>>(), [music], "so the app says there's something to apply");
    }

    #[test]
    fn a_theme_that_can_be_shown_is() {
        let shown = Current::restored(Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT), &Packages::default(), &none_held("shown").1);
        assert_eq!((shown.active(), shown.problem()), (Some(&ActiveTheme::starting()), None));
    }

    #[test]
    fn a_fresh_install_starts_on_the_built_in_gradient() {
        let path = std::env::temp_dir().join(format!("glassdeckd-theme-{}.json", std::process::id()));
        assert_eq!(load(&path).unwrap(), Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT));
        let theme = Theme { stream: Some("monitor-q27g4zd".into()), ..Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT) };
        save(&path, &theme).unwrap();
        assert_eq!(load(&path).unwrap(), theme);
        let _ = fs::remove_file(&path);
    }
}
