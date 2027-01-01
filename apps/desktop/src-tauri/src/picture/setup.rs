//! Which parts the key area has: what was last applied, with the parts the AI names in their place.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_api::{AppliedTheme, Theme, ThemeBackground, ThemeEffect, ThemeStacks, ThemeWidget};
use glassdeck_key_layers::details::LayerDetails;
use glassdeck_key_layers::{LayerId, LayerPriority, Options, StackEntry, Stacks};
use glassdeck_luau::placement::Placement;
use glassdeck_mcp::{Area, ChosenWidget, KeyboardPictureRequest, StartFrom};
use glassdeck_package::{Kind, PackageType, QualifiedId, SourceCanvas, WidgetSize, content_hash};
use glassdeck_proto::{BUILT_IN_BACKGROUND, BUILT_IN_EFFECT};

use super::request::{Package, widget_size};
use crate::check::project::{FoundPackage, Project};
use crate::images::PANEL;
use crate::projects::{AppliedSetup, RunningApp, find_in_library};

/// Every part of the key area, found and checked.
pub struct Setup {
    /// None for a dark one
    pub background: Option<Chosen>,
    pub effect: Option<Chosen>,
    /// The topmost last
    pub widgets: Vec<PlacedWidget>,
    pub layers: Layers,
    pub notes: Vec<String>,
}

pub enum Chosen {
    BuiltIn,
    Package(Package, Options),
}

pub struct PlacedWidget {
    pub package: Package,
    pub options: Options,
    pub placement: Placement,
}

/// The layers that are on, and the key sets they use, by id.
pub struct Layers {
    pub packages: BTreeMap<String, LayerPackage>,
    pub stacks: Stacks,
    pub key_sets: BTreeMap<String, Package>,
}

pub struct LayerPackage {
    pub package: Package,
    pub details: LayerDetails,
}

impl Setup {
    pub fn find(asked: &KeyboardPictureRequest, library: &Path, app: &dyn RunningApp) -> Result<Self> {
        let shelf = Shelf::open(asked.folder.as_deref(), library, app)?;
        let (start, copies, not_shown) = match asked.start_from {
            StartFrom::Keyboard => {
                let applied = app.applied().context("a picture can start from \"empty\" instead")?;
                let not_shown = not_shown(&applied);
                (StartingParts::of(applied.theme), applied.copies, not_shown)
            }
            StartFrom::Empty => (StartingParts::default(), AppliedTheme::default(), Vec::new()),
        };
        let mut setup = Self {
            background: match (&asked.background, start.background) {
                (Some(chosen), _) => Some(shelf.chosen(&chosen.package, &chosen.options, PackageType::Background, BUILT_IN_BACKGROUND)?),
                (None, Some((package, options))) => Some(shelf.applied(package, options, PackageType::Background, BUILT_IN_BACKGROUND)?),
                (None, None) => None,
            },
            effect: match (&asked.effect, start.effect) {
                (Some(chosen), _) => Some(shelf.chosen(&chosen.package, &chosen.options, PackageType::Effect, BUILT_IN_EFFECT)?),
                (None, Some((package, options))) => Some(shelf.applied(package, options, PackageType::Effect, BUILT_IN_EFFECT)?),
                (None, None) => None,
            },
            widgets: match &asked.widgets {
                Some(widgets) => shelf.chosen_widgets(widgets)?,
                None => shelf.applied_widgets(start.widgets)?,
            },
            layers: shelf.layers(stacks(asked, start.stacks)?)?,
            notes: Vec::new(),
        };
        setup.notes.extend(not_shown);
        let stream = start.stream.filter(|_| asked.background.is_none());
        setup.notes.extend(stream.map(|stream| format!("the live stream {stream} is left out, so you see the background under it")));
        setup.notes.extend(setup.widgets.iter().filter_map(size_note));
        setup.notes.extend(overlap_note(&setup.widgets));
        setup.notes.extend(ignored_notes(&setup)?);
        setup.notes.extend(shelf.changed_since_applied(&setup, &copies)?);
        Ok(setup)
    }

    fn packages(&self) -> impl Iterator<Item = &Package> {
        let chosen = [&self.background, &self.effect].into_iter().flatten().filter_map(|chosen| match chosen {
            Chosen::Package(package, _) => Some(package),
            Chosen::BuiltIn => None,
        });
        chosen.chain(self.widgets.iter().map(|widget| &widget.package)).chain(self.layers.packages.values().map(|layer| &layer.package)).chain(self.layers.key_sets.values())
    }
}

/// What the picture has before the AI names anything.
#[derive(Default)]
struct StartingParts {
    background: Option<(String, Options)>,
    stream: Option<String>,
    widgets: Vec<ThemeWidget>,
    effect: Option<(String, Options)>,
    stacks: ThemeStacks,
}

impl StartingParts {
    /// Names every part of a theme, so one that is left out doesn't compile. A canvas looks the same
    /// wherever it runs.
    fn of(Theme { format: _, background: ThemeBackground { package, options, runs_on: _ }, stream, widgets, effect, stacks }: Theme) -> Self {
        Self { background: Some((package, options)), stream, widgets, effect: effect.map(|ThemeEffect { package, options }| (package, options)), stacks }
    }
}

/// The part of the key area asked for, which is all of it unless the AI says.
pub fn area(asked: Option<Area>) -> Result<Area> {
    let (w, h) = PANEL;
    let area = asked.unwrap_or(Area { x: 0, y: 0, w, h });
    ensure!(area.w > 0 && area.h > 0 && fits(area.x, area.w, w) && fits(area.y, area.h, h), "the area {} x {} at {}, {} must be inside the key area, which is {w} x {h}", area.w, area.h, area.x, area.y);
    Ok(area)
}

fn fits(at: u32, size: u32, within: u32) -> bool {
    at.checked_add(size).is_some_and(|end| end <= within)
}

/// Both stacks, with only the layers that are on.
fn stacks(asked: &KeyboardPictureRequest, start: ThemeStacks) -> Result<Stacks> {
    let all_on = |ids: &Vec<String>| ids.iter().map(|id| StackEntry { layer: LayerId(id.clone()), priority: LayerPriority::Normal, controlled: false }).collect();
    let ThemeStacks { base, fn_, controller: _ } = start;
    let base = asked.layers.as_ref().map_or(base, all_on);
    let fn_ = asked.fn_layers.as_ref().map_or(fn_, all_on);
    let controlled: BTreeSet<&str> = base.iter().chain(&fn_).filter(|entry| entry.controlled).map(|entry| entry.layer.0.as_str()).collect();
    if let Some(wrong) = asked.controlled_on.iter().find(|id| !controlled.contains(id.as_str())) {
        let has = if controlled.is_empty() { "there are none".to_owned() } else { format!("they are {}", controlled.into_iter().collect::<Vec<_>>().join(", ")) };
        bail!("{wrong} isn't a Controlled layer of this setup: {has}");
    }
    let on = |stack: Vec<StackEntry>| {
        let kept = stack.into_iter().filter(|entry| !entry.controlled || asked.controlled_on.contains(&entry.layer.0));
        kept.map(|entry| StackEntry { controlled: false, ..entry }).collect()
    };
    Ok(Stacks { base: on(base), fn_: on(fn_) })
}

/// One layer, on in both stacks, with key sets from beside its folder before the library's.
pub fn alone(layer: &Package, library: &Path) -> Result<Layers> {
    let id = layer.id.as_str();
    let Kind::Layer(details) = &layer.kind else { bail!("{id} isn't a layer") };
    let beside = layer.folder.parent().map(Project::found_in).transpose()?;
    let sets = beside.into_iter().flat_map(|project| project.packages).filter(|package| details.sets().contains_key(&package.id));
    let packages = sets.chain([FoundPackage::at(&layer.folder)]).collect();
    let on = StackEntry { layer: LayerId(id.to_owned()), priority: LayerPriority::Normal, controlled: false };
    Places { project: Some(Project { packages, old_layers: Vec::new() }), library }.layers(Stacks::new(vec![on]))
}

/// The package may allow other sizes than when it was applied.
fn size_note(PlacedWidget { package, placement: Placement { w, h, .. }, .. }: &PlacedWidget) -> Option<String> {
    let Kind::Widget(size) = &package.kind else { return None };
    widget_size(&package.id, *size, Some(*w), Some(*h)).err().map(|e| format!("{e}. Glassdeck can't apply it at that size"))
}

/// The picture shows what the AI asks for, also when the user couldn't apply it.
fn overlap_note(widgets: &[PlacedWidget]) -> Option<String> {
    let covered = widgets.iter().enumerate().find_map(|(at, above)| Some((widgets[..at].iter().find(|below| below.placement.overlaps(&above.placement))?, above)));
    covered.map(|(below, above)| format!("{} covers part of {}. Glassdeck can't apply widgets that overlap", above.package.id, below.package.id))
}

fn ignored_notes(setup: &Setup) -> Result<BTreeSet<String>> {
    let parts = [&setup.background, &setup.effect].into_iter().flatten().filter_map(|chosen| match chosen {
        Chosen::Package(package, options) => Some((package, options)),
        Chosen::BuiltIn => None,
    });
    let mut notes = BTreeSet::new();
    for (package, options) in parts.chain(setup.widgets.iter().map(|widget| (&widget.package, &widget.options))) {
        let ignored = package.ignored(options)?;
        notes.extend(ignored.into_iter().map(|option| format!("the applied value of {option} no longer fits {}, so {option} has its default", package.id)));
    }
    Ok(notes)
}

/// What an AI is told of the parts that were applied and that the keyboard doesn't show: all of them, or
/// those that glassdeckd left out.
pub fn not_shown(setup: &AppliedSetup) -> Vec<String> {
    let until = "The user has to apply one that works first";
    if let Some(why) = &setup.problem {
        return vec![format!("the keyboard doesn't show this setup, because glassdeckd can't use what was applied any more: {why}. {until}")];
    }
    left_out(setup).into_iter().map(|id| format!("the keyboard doesn't show {id}, because glassdeckd can't use the copy that was applied any more. {until}")).collect()
}

/// The packages the setup names that the keyboard has no copy of. The built-in ones need none.
pub fn left_out(AppliedSetup { theme, copies, .. }: &AppliedSetup) -> BTreeSet<String> {
    let StartingParts { background, effect, widgets, stacks: ThemeStacks { base, fn_, controller }, stream: _ } = StartingParts::of(theme.clone());
    let packages = background.into_iter().chain(effect).map(|(id, _)| id).chain(widgets.into_iter().map(|widget| widget.package)).chain(controller);
    let packages = packages.chain(base.into_iter().chain(fn_).map(|entry| entry.layer.0));
    packages.filter(|id| ![BUILT_IN_BACKGROUND, BUILT_IN_EFFECT].contains(&id.as_str()) && !copies.packages.iter().any(|copy| copy.package == *id)).collect()
}

/// What an AI is told of a package whose copy in the library isn't the applied one.
pub fn changed_since_applied(id: &str) -> String {
    format!("{id} changed since it was applied, so the keyboard still shows it as it was")
}

/// Where packages are: in the project folder first, then in the library.
struct Places<'a> {
    project: Option<Project>,
    library: &'a Path,
}

/// The packages an AI can name for a setup.
pub(crate) struct Shelf<'a> {
    places: Places<'a>,
    app: &'a dyn RunningApp,
}

impl Places<'_> {
    fn package(&self, id: &str, wanted: PackageType) -> Result<Package> {
        let parsed = QualifiedId::parse(id).ok().filter(|id| id.package_type() == wanted);
        let parsed = parsed.with_context(|| format!("{id} isn't the id of a {wanted}, such as {wanted}.local.user.name"))?;
        let in_project = self.project.as_ref().and_then(|project| project.package(id)).map(|package| package.path.clone());
        let folder = match (in_project, &self.project) {
            (Some(folder), _) => folder,
            (None, None) => find_in_library(&parsed, self.library)?,
            (None, Some(_)) => find_in_library(&parsed, self.library).context("the project folder doesn't have it either")?,
        };
        Package::open(folder)
    }

    fn layer(&self, id: &str) -> Result<LayerPackage> {
        let package = self.package(id, PackageType::Layer)?;
        match &package.kind {
            Kind::Layer(details) => Ok(LayerPackage { details: details.clone(), package }),
            _ => bail!("{id} isn't a layer"),
        }
    }

    fn layers(&self, stacks: Stacks) -> Result<Layers> {
        let ids: BTreeSet<&str> = stacks.base.iter().chain(&stacks.fn_).map(|entry| entry.layer.0.as_str()).collect();
        let packages = ids.into_iter().map(|id| Ok((id.to_owned(), self.layer(id)?))).collect::<Result<BTreeMap<_, _>>>()?;
        let sets: BTreeSet<&str> = packages.values().flat_map(|layer| layer.details.sets().keys()).map(String::as_str).collect();
        let key_sets = sets.into_iter().map(|set| Ok((set.to_owned(), self.package(set, PackageType::KeySet)?))).collect::<Result<BTreeMap<_, _>>>()?;
        Ok(Layers { packages, stacks, key_sets })
    }
}

impl<'a> Shelf<'a> {
    pub(crate) fn open(folder: Option<&str>, library: &'a Path, app: &'a dyn RunningApp) -> Result<Self> {
        let project = folder.map(|folder| {
            ensure!(Path::new(folder).is_absolute(), "{folder:?} isn't a full path. Use one such as C:\\projects\\my-keys");
            Project::folder(Path::new(folder))
        });
        Ok(Self { places: Places { project: project.transpose()?, library }, app })
    }

    pub(crate) fn package(&self, id: &str, wanted: PackageType) -> Result<Package> {
        self.places.package(id, wanted)
    }

    pub(crate) fn layers(&self, stacks: Stacks) -> Result<Layers> {
        self.places.layers(stacks)
    }

    /// What the AI names, with the options it gives.
    pub(crate) fn chosen(&self, id: &str, options: &Options, wanted: PackageType, built_in: &str) -> Result<Chosen> {
        if id == built_in {
            ensure!(options.is_empty(), "{built_in} has no options");
            return Ok(Chosen::BuiltIn);
        }
        let package = self.package(id, wanted)?;
        let options = self.options(&package, options)?;
        Ok(Chosen::Package(package, options))
    }

    /// The options an AI gives. `keyboard` may have given it one that the package no longer takes, and that's
    /// left at its default, as on the keyboard.
    pub(crate) fn options(&self, package: &Package, asked: &Options) -> Result<Options> {
        let ignored = package.ignored(asked)?;
        if !ignored.is_empty() && self.app.applied().is_ok_and(|AppliedSetup { theme, .. }| ignored.iter().all(|path| was_applied(theme.clone(), &package.id, path, &asked[path]))) {
            return Ok(asked.clone());
        }
        package.options(asked)
    }

    /// What was applied. An option that the package no longer has is left at its default, as on the keyboard.
    fn applied(&self, id: String, options: Options, wanted: PackageType, built_in: &str) -> Result<Chosen> {
        if id == built_in {
            return Ok(Chosen::BuiltIn);
        }
        Ok(Chosen::Package(self.applied_package(&id, wanted)?, options))
    }

    fn applied_package(&self, id: &str, wanted: PackageType) -> Result<Package> {
        self.package(id, wanted).with_context(|| format!("the keyboard's setup uses {id}. Name another {wanted} in its place, or start from \"empty\""))
    }

    pub(crate) fn chosen_widgets(&self, asked: &[ChosenWidget]) -> Result<Vec<PlacedWidget>> {
        let widget = |asked: &ChosenWidget| {
            let package = self.package(&asked.package, PackageType::Widget)?;
            let size = widget_size(&package.id, own_size(&package.kind)?, Some(asked.w), Some(asked.h))?;
            let (w, h) = PANEL;
            ensure!(fits(asked.x, size.w, w) && fits(asked.y, size.h, h), "{} reaches outside the key area, which is {w} x {h}", package.id);
            let options = self.options(&package, &asked.options)?;
            Ok(PlacedWidget { package, options, placement: Placement { x: asked.x, y: asked.y, w: size.w, h: size.h } })
        };
        asked.iter().map(widget).collect()
    }

    fn applied_widgets(&self, widgets: Vec<ThemeWidget>) -> Result<Vec<PlacedWidget>> {
        let widget = |ThemeWidget { package, x, y, w, h, options }| {
            let package = self.applied_package(&package, PackageType::Widget)?;
            Ok(PlacedWidget { package, options, placement: Placement { x, y, w, h } })
        };
        widgets.into_iter().map(widget).collect()
    }

    /// The library may have changed since; the keyboard shows it as it was then. A project's own copies are
    /// meant to differ.
    fn changed_since_applied(&self, setup: &Setup, copies: &AppliedTheme) -> Result<Vec<String>> {
        let project = self.places.project.as_ref();
        let mut changed = Vec::new();
        for package in setup.packages().filter(|package| project.is_none_or(|project| project.package(package.id.as_str()).is_none())) {
            let applied = copies.packages.iter().find(|copy| copy.package == package.id.as_str());
            if let Some(copy) = applied && copy.content_hash != content_hash(&package.folder).map_err(|e| package.unbuildable(&e))? {
                changed.push(package.id.as_str());
            }
        }
        changed.sort_unstable();
        changed.dedup();
        Ok(changed.into_iter().map(changed_since_applied).collect())
    }
}

fn was_applied(theme: Theme, id: &QualifiedId, path: &str, value: &serde_json::Value) -> bool {
    let StartingParts { background, effect, widgets, .. } = StartingParts::of(theme);
    let widgets = widgets.into_iter().map(|widget| (widget.package, widget.options));
    background.into_iter().chain(effect).chain(widgets).any(|(package, options)| package == id.as_str() && options.get(path) == Some(value))
}

fn own_size(kind: &Kind<SourceCanvas>) -> Result<WidgetSize> {
    match kind {
        Kind::Widget(size) => Ok(*size),
        _ => bail!("it isn't a widget"),
    }
}
