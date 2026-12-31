//! `keyboard`: the setup the user last applied, as text.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;
use glassdeck_api::{AppliedTheme, RunsOn, Theme, ThemeBackground, ThemeEffect, ThemeStacks, ThemeWidget};
use glassdeck_key_layers::{StackEntry, on_top_first};
use glassdeck_mcp::{AppliedKeyboard, ChosenBackground, ChosenPackage, ChosenWidget, StackedLayer};
use glassdeck_package::{content_hash, json_hash};

use crate::check::project::FoundLayer;
use crate::picture::{changed_since_applied, left_out, not_shown};
use crate::projects::{AppliedSetup, ItemId, RunningApp};

pub fn applied_keyboard(library: &Path, app: &dyn RunningApp) -> Result<AppliedKeyboard> {
    let applied = app.applied()?;
    let items = applied_items(&applied);
    let not_shown = not_shown(&applied);
    let mut keyboard = listed(applied.theme);
    keyboard.notes.extend(not_shown);
    keyboard.notes.extend(items.iter().filter_map(|(id, hash)| library_note(id, hash.as_deref(), library)));
    Ok(keyboard)
}

/// Names every part of a theme, so one that is left out doesn't compile.
fn listed(Theme { format: _, background, stream, widgets, effect, stacks: ThemeStacks { base, fn_, controller } }: Theme) -> AppliedKeyboard {
    let ThemeBackground { package, options, runs_on } = background;
    let runs_on = match runs_on {
        RunsOn::Keyboard => glassdeck_mcp::RunsOn::Keyboard,
        RunsOn::Host => glassdeck_mcp::RunsOn::Pc,
    };
    AppliedKeyboard {
        background: ChosenBackground { package, options, runs_on: Some(runs_on) },
        effect: effect.map(|ThemeEffect { package, options }| ChosenPackage { package, options }),
        widgets: widgets.into_iter().map(|ThemeWidget { package, x, y, w, h, options }| ChosenWidget { package, x, y, w, h, options }).collect(),
        layers: topmost_first(&base),
        fn_layers: topmost_first(&fn_),
        controller,
        notes: stream.map(|stream| format!("the live stream {stream} covers the background while it's running")).into_iter().collect(),
    }
}

fn topmost_first(stack: &[StackEntry]) -> Vec<StackedLayer> {
    let every_layer = stack.iter().map(|entry| entry.layer.clone()).collect::<BTreeSet<_>>();
    on_top_first(stack, &every_layer).into_iter().map(|entry| StackedLayer { id: entry.layer.0.clone(), controlled: entry.controlled }).collect()
}

/// Every package and layer of the setup, with the hash of the copy that is on the keyboard, if one is. That
/// includes the key sets, which only the layers name.
fn applied_items(applied: &AppliedSetup) -> BTreeMap<String, Option<String>> {
    let AppliedTheme { packages, layers } = applied.copies.clone();
    let copies = packages.into_iter().map(|copy| (copy.package, copy.content_hash)).chain(layers.into_iter().map(|copy| (copy.layer.0, copy.content_hash)));
    left_out(applied).into_iter().map(|id| (id, None)).chain(copies.map(|(id, hash)| (id, Some(hash)))).collect()
}

/// How the library's copy of an item differs from the one that was applied, if it does.
fn library_note(id: &str, applied: Option<&str>, library: &Path) -> Option<String> {
    let found = ItemId::parse(id).and_then(|item| Ok((item.find_in_library(library)?, item)));
    let Ok((path, item)) = found else {
        let still = if applied.is_some() { ". The keyboard still has it" } else { "" };
        return Some(format!("{id} isn't in the library any more, so `read` can't give it{still}"));
    };
    let now = match item {
        ItemId::Package(_) => content_hash(&path),
        ItemId::Layer { .. } => FoundLayer::at(path).read().and_then(|layer| json_hash(&layer)),
    };
    match now {
        Ok(now) => applied.filter(|applied| *applied != now).map(|_| changed_since_applied(id)),
        Err(e) => {
            let still = if applied.is_some() { ". The keyboard still shows it as it was applied" } else { "" };
            Some(format!("{id} can't be read in the library any more: {e:#}{still}"))
        }
    }
}
