//! The setup an AI asks for: the one the user last applied, with the parts it names in their place.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use glassdeck_api::{RunsOn, Theme, ThemeBackground, ThemeEffect, ThemeWidget};
use glassdeck_key_layers::{LayerId, LayerPriority, StackEntry, Stacks, on_top_first};
use glassdeck_luau::placement::{Placement, PlacedWidget, check_widgets};
use glassdeck_mcp::{ApplyRequest, ChosenBackground, Part as Asked, StackedLayer};
use glassdeck_package::{Content, DeckManifest, Kind, PackageType, QualifiedId, content_hash, json_hash};
use glassdeck_proto::{BUILT_IN_BACKGROUND, BUILT_IN_EFFECT};
use serde::Serialize;
use specta::Type;

use super::changes::{Changed, Difference, Unsent, background_changes, layer_changes, package_changes, widget_changes};
use crate::check::Folders;
use crate::key_layers::in_own_folder;
use crate::picture::{Chosen, Layers, Package, Shelf, check_layers};
use crate::projects::{AppliedSetup, ItemId, RunningApp};

/// What accepting changes. The page puts `parts` of `wanted` in the setup that is applied then, so
/// everything else stays.
#[derive(Clone, Debug, Serialize, Type)]
pub struct SetupChange {
    pub wanted: Theme,
    pub parts: Vec<ThemePart>,
    pub sections: Vec<ChangeSection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ThemePart {
    KeyLayers,
    FnLayers,
    Controller,
    Background,
    KeyEffect,
    Widgets,
}

/// The rows the dialog has for one part.
#[derive(Clone, Debug, Serialize, Type)]
pub struct ChangeSection {
    /// None for the key sets, which only change with a new version
    pub part: Option<ThemePart>,
    pub rows: Vec<ChangeRow>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ChangeRow {
    pub name: String,
    pub controlled: bool,
    pub differences: Vec<Difference>,
}

pub struct Proposal {
    pub change: SetupChange,
    /// Of everything it uses, by id
    pub versions: BTreeMap<String, String>,
    pub notes: Vec<String>,
}

impl Proposal {
    /// Fails for what the Overview couldn't apply either.
    pub fn find(asked: &ApplyRequest, folders: &Folders, app: &dyn RunningApp) -> Result<Self> {
        let applied = app.applied()?;
        let library = &folders.library;
        let shelf = Shelf::open(None, library, app)?;
        let wanted = wanted(asked, applied.theme.clone(), &shelf)?;
        let used = Used::find(&wanted, &shelf, &folders.scratch)?;
        for package in used.packages.values() {
            app.check_idle(&ItemId::Package(package.id.clone()))?;
        }
        let unsent = used.unsent(&applied);
        let changes = changes(&applied.theme, &wanted, &unsent);
        let parts = changes.iter().filter(|(_, changed)| changed.iter().any(|row| !matches!(row.differences[..], [Difference::NewVersion | Difference::NotOnKeyboard]))).filter_map(|(part, _)| *part).collect();
        let sections = changes.into_iter().map(|(part, changed)| ChangeSection { part, rows: changed.into_iter().map(|row| used.row(row, library)).collect() }).collect();
        let covered = wanted.stream.as_ref().filter(|_| asked.background.is_some());
        let notes = covered.map(|stream| format!("the live stream {stream} still covers the background while it's running")).into_iter().collect();
        Ok(Self { change: SetupChange { wanted, parts, sections }, versions: used.versions, notes })
    }

    /// The packages the keyboard needs for it, with the key sets of its layers.
    pub fn packages(&self) -> BTreeSet<String> {
        self.versions.keys().filter(|id| QualifiedId::parse(id).is_ok()).cloned().collect()
    }
}

fn wanted(asked: &ApplyRequest, applied: Theme, shelf: &Shelf) -> Result<Theme> {
    let ApplyRequest { layers, fn_layers, controller, background, effect, widgets } = asked;
    let mut wanted = applied;
    if let Some(layers) = layers {
        wanted.stacks.base = stack(layers, &wanted.stacks.base).context("in `layers`")?;
    }
    if let Some(layers) = fn_layers {
        wanted.stacks.fn_ = stack(layers, &wanted.stacks.fn_).context("in `fn_layers`")?;
    }
    match controller {
        Asked::Kept => {}
        Asked::Nothing => wanted.stacks.controller = None,
        Asked::Chosen(id) => wanted.stacks.controller = Some(id.clone()),
    }
    if let Some(chosen) = background {
        wanted.background = background_asked(chosen, wanted.background.runs_on, shelf)?;
    }
    match effect {
        Asked::Kept => {}
        Asked::Nothing => wanted.effect = None,
        Asked::Chosen(chosen) => {
            shelf.chosen(&chosen.package, &chosen.options, PackageType::Effect, BUILT_IN_EFFECT)?;
            wanted.effect = Some(ThemeEffect { package: chosen.package.clone(), options: chosen.options.clone() });
        }
    }
    if let Some(widgets) = widgets {
        let placed = shelf.chosen_widgets(widgets)?;
        let widgets = placed.into_iter().map(|widget| {
            let Placement { x, y, w, h } = widget.placement;
            ThemeWidget { package: widget.package.id.to_string(), x, y, w, h, options: widget.options }
        });
        wanted.widgets = widgets.collect();
    }
    Ok(wanted)
}

/// It stays where the user's background runs `now`, unless the AI says where. Only the user's own canvases run on the PC.
fn background_asked(chosen: &ChosenBackground, now: RunsOn, shelf: &Shelf) -> Result<ThemeBackground> {
    let ChosenBackground { package: id, options, runs_on } = chosen;
    let found = shelf.chosen(id, options, PackageType::Background, BUILT_IN_BACKGROUND)?;
    let runs_on_pc = matches!(found, Chosen::Package(package, _) if matches!(package.kind, Kind::Background(Content::Canvas(_))));
    let runs_on = match runs_on {
        None if runs_on_pc => now,
        None | Some(glassdeck_mcp::RunsOn::Keyboard) => RunsOn::Keyboard,
        Some(glassdeck_mcp::RunsOn::Pc) => {
            ensure!(runs_on_pc, "{id} can't run on the pc: only a canvas from the library can. Leave out `runs_on`");
            RunsOn::Host
        }
    };
    Ok(ThemeBackground { package: id.clone(), options: options.clone(), runs_on })
}

/// The stack in the order asked for. Priority orders a stack first, so a layer gets the highest priority there is below it.
fn stack(asked: &[StackedLayer], applied: &[StackEntry]) -> Result<Vec<StackEntry>> {
    let mut seen = BTreeSet::new();
    if let Some(twice) = asked.iter().find(|layer| !seen.insert(&layer.id)) {
        anyhow::bail!("{} is there twice", twice.id);
    }
    let own_priority = |id: &str| applied.iter().find(|entry| entry.layer.0 == id).map_or(LayerPriority::Normal, |entry| entry.priority);
    let mut highest_below = LayerPriority::Low;
    let mut stack: Vec<StackEntry> = asked
        .iter()
        .rev()
        .map(|StackedLayer { id, controlled }| {
            // High comes first in their order
            highest_below = highest_below.min(own_priority(id));
            StackEntry { layer: LayerId(id.clone()), priority: highest_below, controlled: *controlled }
        })
        .collect();
    stack.reverse();
    Ok(stack)
}

/// Everything a theme takes from the library, checked.
struct Used {
    layers: Layers,
    /// Those the theme names itself, and not the key sets of its layers
    packages: BTreeMap<String, Package>,
    versions: BTreeMap<String, String>,
}

impl Used {
    fn find(theme: &Theme, shelf: &Shelf, scratch: &Path) -> Result<Self> {
        let layers = shelf.layers(Stacks { base: theme.stacks.base.clone(), fn_: theme.stacks.fn_.clone() })?;
        in_own_folder(scratch, |scratch| check_layers(&layers, scratch).map(drop))?;
        let named = std::iter::once((&theme.background.package, PackageType::Background));
        let named = named.chain(theme.effect.iter().map(|effect| (&effect.package, PackageType::Effect)));
        let named = named.chain(theme.widgets.iter().map(|widget| (&widget.package, PackageType::Widget)));
        let named = named.chain(theme.stacks.controller.iter().map(|id| (id, PackageType::Controller)));
        let named: BTreeMap<&String, PackageType> = named.filter(|(id, _)| !is_built_in(id)).collect();
        let packages = named.into_iter().map(|(id, kind)| Ok((id.clone(), shelf.package(id, kind)?))).collect::<Result<BTreeMap<_, _>>>()?;
        check_places(&theme.widgets, &packages)?;
        let mut versions = BTreeMap::new();
        for (id, package) in packages.iter().chain(&layers.key_sets) {
            versions.insert(id.clone(), content_hash(&package.folder).map_err(|e| package.unbuildable(&e))?);
        }
        for (id, layer) in &layers.files {
            versions.insert(id.clone(), json_hash(layer)?);
        }
        Ok(Self { layers, packages, versions })
    }

    /// What has to go to the keyboard. A key set that comes with a new layer isn't one of them, as the layer is.
    fn unsent(&self, AppliedSetup { theme, copies, .. }: &AppliedSetup) -> Unsent {
        let packages = copies.packages.iter().map(|copy| (copy.package.as_str(), (&copy.content_hash, copy.on_keyboard != Some(false))));
        let applied: BTreeMap<&str, (&String, bool)> = packages.chain(copies.layers.iter().map(|copy| (copy.layer.0.as_str(), (&copy.content_hash, true)))).collect();
        let difference = |id: &str| match applied.get(id) {
            None => Some(Difference::NotOnKeyboard),
            Some((hash, _)) if self.versions.get(id) != Some(*hash) => Some(Difference::NewVersion),
            Some((_, on_keyboard)) => (!on_keyboard).then_some(Difference::NotOnKeyboard),
        };
        let stacked = |id: &str| theme.stacks.base.iter().chain(&theme.stacks.fn_).any(|entry| entry.layer.0 == id);
        let comes_with_a_layer = |set: &str| {
            let mut users = self.layers.files.iter().filter(|(_, layer)| layer.sets.contains_key(set));
            !applied.contains_key(set) && users.all(|(id, _)| !stacked(id) || difference(id).is_some())
        };
        let ids = self.versions.keys().filter(|id| !(self.layers.key_sets.contains_key(*id) && comes_with_a_layer(id)));
        ids.filter_map(|id| Some((id.clone(), difference(id)?))).collect()
    }

    fn row(&self, Changed { id, controlled, differences }: Changed, library: &Path) -> ChangeRow {
        let package = self.packages.get(&id).or_else(|| self.layers.key_sets.get(&id));
        let name = match (self.layers.files.get(&id), package) {
            (Some(layer), _) => Some(layer.name.clone()),
            (None, Some(package)) => title_of(&package.folder),
            (None, None) => name_of_removed(&id, library),
        };
        ChangeRow { name: name.unwrap_or(id), controlled, differences }
    }
}

fn check_places(widgets: &[ThemeWidget], packages: &BTreeMap<String, Package>) -> Result<()> {
    let placed = widgets.iter().map(|widget| {
        let placement = Placement { x: widget.x, y: widget.y, w: widget.w, h: widget.h };
        Ok(PlacedWidget { package: QualifiedId::parse(&widget.package)?, placement })
    });
    check_widgets(&placed.collect::<Result<Vec<_>>>()?, |id| match packages.get(id.as_str())?.kind {
        Kind::Widget(size) => Some(size),
        _ => None,
    })
}

fn is_built_in(id: &str) -> bool {
    [BUILT_IN_BACKGROUND, BUILT_IN_EFFECT].contains(&id)
}

fn title_of(folder: &Path) -> Option<String> {
    DeckManifest::read(folder).ok().map(|(manifest, _)| manifest.title)
}

/// The library may not have it any more, or not in a state that reads.
fn name_of_removed(id: &str, library: &Path) -> Option<String> {
    match id {
        BUILT_IN_BACKGROUND => return Some("Gradient".to_owned()),
        BUILT_IN_EFFECT => return Some("Ring".to_owned()),
        _ => {}
    }
    let item = ItemId::parse(id).ok()?;
    let path = item.find_in_library(library).ok()?;
    match item {
        ItemId::Package(_) => title_of(&path),
        ItemId::Layer { .. } => crate::key_layers::read_layer_file(&path).ok().map(|layer| layer.name),
    }
}

/// Each part that has changes, in the order the dialog shows them.
fn changes(applied: &Theme, wanted: &Theme, unsent: &Unsent) -> Vec<(Option<ThemePart>, Vec<Changed>)> {
    let (before, after) = (&applied.stacks, &wanted.stacks);
    let effect = |theme: &'_ Theme| theme.effect.clone();
    let (old_effect, new_effect) = (effect(applied), effect(wanted));
    let id_of = |effect: &Option<ThemeEffect>| effect.as_ref().map(|effect| effect.package.clone());
    let sections = [
        (Some(ThemePart::KeyLayers), layer_changes(&sorted(&before.base), &sorted(&after.base), unsent)),
        (Some(ThemePart::FnLayers), layer_changes(&sorted(&before.fn_), &sorted(&after.fn_), unsent)),
        (None, key_set_changes(unsent)),
        (Some(ThemePart::Controller), package_changes(before.controller.as_deref(), after.controller.as_deref(), true, unsent)),
        (Some(ThemePart::Background), background_changes(&applied.background, &wanted.background, unsent)),
        (Some(ThemePart::KeyEffect), package_changes(id_of(&old_effect).as_deref(), id_of(&new_effect).as_deref(), old_effect == new_effect, unsent)),
        (Some(ThemePart::Widgets), widget_changes(&applied.widgets, &wanted.widgets, unsent)),
    ];
    sections.into_iter().filter(|(_, changed)| !changed.is_empty()).collect()
}

fn sorted(stack: &[StackEntry]) -> Vec<StackEntry> {
    let all = stack.iter().map(|entry| entry.layer.clone()).collect();
    on_top_first(stack, &all).into_iter().cloned().collect()
}

fn key_set_changes(unsent: &Unsent) -> Vec<Changed> {
    let sets = unsent.iter().filter(|(id, _)| QualifiedId::parse(id).is_ok_and(|id| id.package_type() == PackageType::KeySet));
    sets.map(|(id, difference)| Changed { id: id.clone(), controlled: false, differences: vec![*difference] }).collect()
}
