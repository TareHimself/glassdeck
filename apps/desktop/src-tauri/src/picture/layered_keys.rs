//! The keyboard's keys, with what the layers put on them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use glassdeck_key_layers::doc::{CheckedDoc, KeyLayersDoc, SentLayer};
use glassdeck_key_layers::{LayerId, Shown, Slot, active, keyboard_label, view};
use glassdeck_widget::Installed;
use glassdeck_widget::caps::{self, Cap, Face, Labels};
use glassdeck_widget::key_set::{RunningSet, declare};
use glassdeck_widget::keys::placed_keys;

use super::keys::{labels, layer_of};
use super::layer_scripts::{Hosts, LayerScripts, ScriptedLayer};
use super::log::Log;
use super::presses::{Held, KeyChange};
use super::running_keys::RunningKeys;
use super::setup::Layers;
use super::stack::Layer;
use super::{Moment, Part, Studio};
use crate::effect_preview::LAYOUT;
use crate::images::PANEL;

/// Layers that the keyboard can use, with the packages they run.
pub struct CheckedLayers {
    doc: CheckedDoc,
    sets: BTreeMap<String, Installed>,
    scripted: BTreeMap<LayerId, ScriptedLayer>,
}

/// The layers and the key sets they use, built in `scratch`, or why the keyboard can't use them.
pub fn check_layers(layers: &Layers, scratch: &Path) -> Result<CheckedLayers> {
    let mut sets = BTreeMap::new();
    let mut key_sets = BTreeMap::new();
    for (id, package) in &layers.key_sets {
        let installed = package.installed(&package.deck(scratch)?, scratch)?;
        key_sets.insert(id.clone(), declare(&installed.package).map_err(|e| package.unbuildable(&e))?);
        sets.insert(id.clone(), installed);
    }
    let mut sent = BTreeMap::new();
    let mut scripted = BTreeMap::new();
    for (id, layer) in &layers.packages {
        let deck = Rc::new(layer.package.deck(scratch)?);
        let has_script = deck.runs_a_script()?;
        sent.insert(id.clone(), SentLayer { title: layer.package.title.clone(), details: layer.details.clone(), scripted: has_script });
        if has_script {
            let installed = layer.package.installed(&deck, scratch)?;
            scripted.insert(LayerId(id.clone()), ScriptedLayer { deck, installed });
        }
    }
    let doc = KeyLayersDoc { layers: sent, stacks: layers.stacks.clone(), key_sets, controller: None };
    let doc = doc.check().map_err(|e| anyhow!("{e}\nRun `check` on the layer to find every error"))?;
    Ok(CheckedLayers { doc, sets, scripted })
}

/// A key set or a layer that fails gives its keys back.
pub struct LayeredKeys {
    labels: Labels,
    doc: CheckedDoc,
    scripts: LayerScripts,
    held: Held,
    /// What each key shows now, by slot
    view: Vec<Shown>,
    installed: BTreeMap<String, Installed>,
    /// Only the sets with a key that shows, as on the keyboard
    sets: BTreeMap<String, RunningKeys<RunningSet>>,
    log: Log,
    /// The package that heard each held key go down, which hears it come up too
    pressed: BTreeMap<usize, String>,
}

impl LayeredKeys {
    pub fn start(layers: &Layers, hosts: Hosts, studio: &Studio) -> Result<Self> {
        let CheckedLayers { doc, sets, scripted } = check_layers(layers, studio.scratch)?;
        let unplaced = doc.place(LAYOUT, &BTreeMap::new()).unplaced;
        if !unplaced.is_empty() {
            studio.log.note_once(format!("the preview uses an ANSI keyboard, which has no {}, so nothing shows for that key", unplaced.join(", ")));
        }
        let scripts = LayerScripts::start(scripted, hosts, studio)?;
        let mut keys = Self { labels: labels(), doc, scripts, held: Held::default(), view: Vec::new(), installed: sets, sets: BTreeMap::new(), log: studio.log.clone(), pressed: BTreeMap::new() };
        keys.scripts.follow();
        keys.show()?;
        Ok(keys)
    }

    pub fn scripts(&self) -> &LayerScripts {
        &self.scripts
    }

    pub fn layers(&self) -> Vec<Layer> {
        let caps: Vec<(usize, Cap)> = (0..self.view.len()).map(|slot| (slot, self.cap(slot))).collect();
        caps::draw(&self.labels, &caps, PANEL.0 as usize, PANEL.1 as usize).iter().map(|cap| layer_of(cap, 0, 0)).collect()
    }

    fn cap(&self, slot: usize) -> Cap {
        let keymap = &self.labels.keymap;
        let (layer, shift) = self.held.modifiers(keymap);
        match &self.view[slot] {
            Shown::Keyboard(label) => Cap::Label(label.clone()),
            Shown::Placed(placed) => match self.look(&placed.set.0, slot) {
                Some(face) => Cap::Placed { name: keymap.label(layer.keymap_layer(), slot), face },
                None => Cap::Label(Slot::new(slot).map(|slot| keyboard_label(keymap, layer, slot, shift)).unwrap_or_default()),
            },
        }
    }

    /// What the package has drawn there. None if it has stopped.
    fn look(&self, package: &str, slot: usize) -> Option<Face> {
        let of_set = self.sets.get(package).filter(|set| !set.has_stopped()).map(|set| set.look(slot));
        of_set.or_else(|| self.scripts.keys(package).map(|keys| keys.look(slot)))
    }

    pub fn hear(&mut self, layer: &LayerId, message: u16, payload: &[u8]) -> Result<()> {
        self.scripts.hear(layer, message, payload);
        self.follow().map(drop)
    }

    pub fn turn_off(&mut self, layer: &LayerId) -> Result<()> {
        self.scripts.turn_off(layer);
        self.show()
    }

    /// Runs everything up to `now`.
    pub fn run(&mut self, now: Instant) -> Result<()> {
        self.scripts.run(now);
        self.sets.values_mut().for_each(|set| set.tick(now));
        self.follow()?;
        self.draw();
        if self.follow()? {
            self.draw();
        }
        Ok(())
    }

    fn draw(&mut self) {
        self.sets.values_mut().for_each(RunningKeys::draw);
        self.scripts.draw();
    }

    /// Shows what the scripts did to their layers, and says whether that changed anything.
    fn follow(&mut self) -> Result<bool> {
        let changed = self.scripts.follow();
        if changed {
            self.show()?;
        }
        Ok(changed)
    }

    /// Shows what the layers put on the keys for the Fn and Shift that are held now.
    fn show(&mut self) -> Result<()> {
        let keymap = &self.labels.keymap;
        let (layer, shift) = self.held.modifiers(keymap);
        let placed = self.doc.place(LAYOUT, self.scripts.now());
        let on = active(placed.stacks.without(self.scripts.off()).on(layer), &placed.library, &BTreeSet::new())?;
        self.view = view(&on, keymap, layer, shift);
        let label = |slot| keyboard_label(keymap, layer, slot, shift);
        let mut shown = placed_keys(&self.view, LAYOUT, label, |slot| caps::cap_size(LAYOUT, slot, PANEL.0 as usize, PANEL.1 as usize));
        self.scripts.show(&mut shown);
        self.sets.retain(|id, _| shown.contains_key(id));
        for (id, keys) in shown {
            let installed = self.installed.get(&id).with_context(|| format!("the layers use {id}, which is missing"))?;
            self.sets.entry(id).or_insert_with(|| RunningKeys::set(installed.clone(), &self.log)).show(keys);
        }
        Ok(())
    }

    fn press(&mut self, key: usize, down: bool) {
        let package = match (down, self.view.get(key)) {
            (true, Some(Shown::Placed(placed))) => Some(placed.set.0.clone()),
            (true, _) => None,
            (false, _) => self.pressed.remove(&key),
        };
        let Some(id) = package else { return };
        match self.sets.get_mut(&id) {
            Some(set) => set.press(key, down),
            None => self.scripts.press(&id, key, down),
        }
        if down {
            self.pressed.insert(key, id);
        }
    }
}

impl Part for LayeredKeys {
    fn key(&mut self, change: KeyChange, _: Instant) -> Result<()> {
        self.press(change.key, change.down);
        self.held.follow(change);
        self.scripts.follow();
        self.show()
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        self.run(moment.now)
    }
}
