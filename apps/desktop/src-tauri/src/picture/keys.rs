//! What keys show, and their pixels.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_key_layers::doc::{CheckedDoc, KeyLayersDoc, Placed, SentLayer};
use glassdeck_key_layers::{Options, Shown, Slot, active, keyboard_label, view};
use glassdeck_layout::keymap::Keymap;
use glassdeck_luau::options::{KeySetConfig, KeySetScript, Panel};
use glassdeck_mcp::{LogKind, OptionValues};
use glassdeck_widget::caps::{self, Cap, DrawnCap, Face, Labels};
use glassdeck_widget::key_set::{KeySet, declare};
use glassdeck_widget::keys::{ShownKey, placed_keys};
use glassdeck_widget::{Installed, PackageScript, built_in_font};

use super::log::Log;
use super::presses::{Held, KeyChange};
use super::request::{Package, check_options};
use super::setup::Layers;
use super::stack::Layer;
use super::{Moment, Part, Studio};
use crate::effect_preview::{LAYOUT, still_key};
use crate::images::PANEL;
use crate::key_layers::preview_key;

const GAP: u32 = 12;
const MARGIN: u32 = 24;

pub fn keymap() -> Keymap {
    Keymap::default_for(LAYOUT)
}

fn labels() -> Labels {
    Labels { font: built_in_font(), variant: LAYOUT, keymap: keymap() }
}

/// Every key of the keyboard with its own label.
pub fn plain() -> Vec<Layer> {
    let labels = labels();
    caps::draw(&labels, &caps::base_caps(&labels), PANEL.0 as usize, PANEL.1 as usize).iter().map(|cap| layer_of(cap, 0, 0)).collect()
}

fn layer_of(cap: &DrawnCap, x: u32, y: u32) -> Layer {
    Layer::from_argb(cap.x + x, cap.y + y, (cap.w, cap.h), &cap.pixels)
}

/// A key set and the latest look of each of its keys. The keys it sends go nowhere.
struct RunningSet {
    id: String,
    set: KeySet,
    shown: Vec<ShownKey>,
    looks: BTreeMap<usize, Face>,
    last_frame: Option<Instant>,
    stopped: bool,
    log: Log,
}

impl RunningSet {
    fn start(installed: Installed, log: &Log) -> Self {
        let id = installed.package.id().to_string();
        let set = KeySet::start(installed, Some(log.printer(&id)));
        Self { id, set, shown: Vec::new(), looks: BTreeMap::new(), last_frame: None, stopped: false, log: log.clone() }
    }

    fn show(&mut self, keys: Vec<ShownKey>) {
        for gone in self.shown.iter().filter(|shown| !keys.iter().any(|key| shown.goes_on_as(key))) {
            self.looks.remove(&gone.slot);
        }
        self.set.show(keys.clone());
        self.shown = keys;
        self.note_error();
    }

    fn press(&mut self, slot: usize, down: bool) {
        self.set.press(slot, down);
        self.note_error();
    }

    fn step(&mut self, now: Instant) {
        let since_last = self.set.wants_frame().then(|| self.last_frame.map_or(super::STEP, |at| now - at));
        self.last_frame = since_last.map(|_| now);
        self.set.tick(now, since_last);
        let drawn = self.set.draw(built_in_font());
        self.looks.extend(drawn.into_iter().map(|(shown, look)| (shown.slot, Face::Picture(Arc::new(look)))));
        drop(self.set.take_sends());
        self.note_error();
    }

    /// Called after everything that runs the script, because the set can be gone before the next step.
    fn note_error(&mut self) {
        if !self.stopped && let Some(error) = self.set.error() {
            self.log.add(&self.id, LogKind::Error, error.to_owned());
            self.looks.clear();
            self.stopped = true;
        }
    }

    fn look(&self, slot: usize) -> Face {
        self.looks.get(&slot).cloned().unwrap_or(Face::Empty)
    }
}

/// The keyboard's keys, with what the layers put on them. A key set that stops gives its keys back.
pub struct LayeredKeys {
    labels: Labels,
    layers: Placed,
    held: Held,
    /// What each key shows now, by slot
    view: Vec<Shown>,
    installed: BTreeMap<String, Installed>,
    /// Only the sets with a key that shows, as on the keyboard
    running: BTreeMap<String, RunningSet>,
    log: Log,
    /// The set that heard each held key go down, which hears it come up too
    pressed: BTreeMap<usize, String>,
}

/// The layers with the keys of their sets, which are built in `scratch`, or why the keyboard can't use them.
pub fn check_layers(layers: &Layers, scratch: &Path) -> Result<(CheckedDoc, BTreeMap<String, Installed>)> {
    let mut sets = BTreeMap::new();
    let mut key_sets = BTreeMap::new();
    for (id, package) in &layers.key_sets {
        let installed = package.installed(&package.deck(scratch)?, scratch)?;
        key_sets.insert(id.clone(), declare(&installed.package).map_err(|e| package.unbuildable(&e))?);
        sets.insert(id.clone(), installed);
    }
    let sent = layers.packages.iter().map(|(id, layer)| (id.clone(), SentLayer { title: layer.package.title.clone(), details: layer.details.clone(), scripted: false }));
    let doc = KeyLayersDoc { layers: sent.collect(), stacks: layers.stacks.clone(), key_sets, controller: None };
    let checked = doc.check().map_err(|e| anyhow!("{e}\nRun `check` on the layer to find every mistake"))?;
    Ok((checked, sets))
}

impl LayeredKeys {
    pub fn start(layers: &Layers, studio: &mut Studio) -> Result<Self> {
        let (checked, sets) = check_layers(layers, studio.scratch).context("there is no picture")?;
        let labels = labels();
        let layers = checked.place(LAYOUT, &BTreeMap::new());
        if !layers.unplaced.is_empty() {
            studio.notes.push(format!("the keyboard in the picture is ANSI and has no {}, so nothing shows there", layers.unplaced.join(", ")));
        }
        let mut keys = Self { labels, layers, held: Held::default(), view: Vec::new(), installed: sets, running: BTreeMap::new(), log: studio.log.clone(), pressed: BTreeMap::new() };
        keys.show()?;
        Ok(keys)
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
            Shown::Placed(placed) => match self.running.get(&placed.set.0).filter(|set| !set.stopped) {
                Some(set) => Cap::Placed { name: keymap.label(layer.keymap_layer(), slot), face: set.look(slot) },
                None => Cap::Label(Slot::new(slot).map(|slot| keyboard_label(keymap, layer, slot, shift)).unwrap_or_default()),
            },
        }
    }

    /// Shows what the layers put on the keys for the Fn and Shift that are held now.
    fn show(&mut self) -> Result<()> {
        let keymap = &self.labels.keymap;
        let (layer, shift) = self.held.modifiers(keymap);
        let on = active(self.layers.stacks.on(layer), &self.layers.library, &BTreeSet::new())?;
        self.view = view(&on, keymap, layer, shift);
        let label = |slot| keyboard_label(keymap, layer, slot, shift);
        let shown = placed_keys(&self.view, LAYOUT, label, |slot| caps::cap_size(LAYOUT, slot, PANEL.0 as usize, PANEL.1 as usize));
        self.running.retain(|id, _| shown.contains_key(id));
        for (id, keys) in shown {
            let installed = self.installed.get(&id).with_context(|| format!("the layers use {id}, which isn't here"))?;
            self.running.entry(id).or_insert_with(|| RunningSet::start(installed.clone(), &self.log)).show(keys);
        }
        Ok(())
    }

    fn press(&mut self, key: usize, down: bool) {
        let set = match (down, self.view.get(key)) {
            (true, Some(Shown::Placed(placed))) => Some(placed.set.0.clone()),
            (true, _) => None,
            (false, _) => self.pressed.remove(&key),
        };
        let Some(id) = set else { return };
        if let Some(running) = self.running.get_mut(&id) {
            running.press(key, down);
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
        self.show()
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        self.running.values_mut().for_each(|set| set.step(moment.now));
        Ok(())
    }
}

/// Every key of one key set side by side, each with its id.
pub struct KeySheet {
    running: RunningSet,
    /// A key's place in here is its slot
    keys: Vec<PlacedKey>,
}

struct PlacedKey {
    id: String,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl KeySheet {
    pub fn start(package: &Package, options: &OptionValues, studio: &Studio) -> Result<Self> {
        let installed = package.installed(&package.deck(studio.scratch)?, studio.scratch)?;
        let declared = declare(&installed.package).map_err(|e| package.unbuildable(&e))?;
        ensure!(!declared.is_empty(), "{} has no keys to draw. Its config.luau or manifest.json declares them", package.id);
        let config = key_set_config(package)?;
        let keys = grid(declared.into_keys().collect());
        let given = SetOptions::split(options, &config)?;
        let shown = keys.iter().enumerate().map(|(slot, key)| ShownKey {
            slot,
            on: preview_key(),
            id: key.id.clone(),
            options: Arc::new(given.of_key(&key.id, &config)),
            set_options: Arc::clone(&given.of_set),
            size: (key.w, key.h),
        });
        let mut running = RunningSet::start(installed, &studio.log);
        running.show(shown.collect());
        Ok(Self { running, keys })
    }

    pub fn find(&self, id: &str) -> Result<usize> {
        let ids = || self.keys.iter().map(|key| key.id.as_str()).collect::<Vec<_>>().join(", ");
        self.keys.iter().position(|key| key.id == id).with_context(|| format!("{} has no key {id}. It has {}", self.running.id, ids()))
    }

    pub fn size(&self) -> (u32, u32) {
        let right = self.keys.iter().map(|key| key.x + key.w).max().unwrap_or(0);
        let bottom = self.keys.iter().map(|key| key.y + key.h).max().unwrap_or(0);
        (right + MARGIN, bottom + MARGIN)
    }

    pub fn layers(&self) -> Vec<Layer> {
        let cap = |(slot, key): (usize, &PlacedKey)| {
            let look = Cap::Placed { name: key.id.clone(), face: self.running.look(slot) };
            layer_of(&caps::draw_one(built_in_font(), &look, key.w, key.h), key.x, key.y)
        };
        self.keys.iter().enumerate().map(cap).collect()
    }
}

impl Part for KeySheet {
    fn key(&mut self, change: KeyChange, _: Instant) -> Result<()> {
        self.running.press(change.key, change.down);
        Ok(())
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        self.running.step(moment.now);
        Ok(())
    }
}

/// The keys in rows, about as many across as down, each as big as a letter key or as wide as its id.
fn grid(ids: Vec<String>) -> Vec<PlacedKey> {
    let across = (1..).find(|across| across * across >= ids.len()).expect("some square is big enough");
    let (w, h) = caps::cap_size(LAYOUT, usize::from(still_key()), PANEL.0 as usize, PANEL.1 as usize).expect("the J key is on the layout");
    let mut keys: Vec<PlacedKey> = Vec::with_capacity(ids.len());
    for (n, id) in ids.into_iter().enumerate() {
        let x = if n % across == 0 { MARGIN } else { keys.last().map_or(MARGIN, |left| left.x + left.w + GAP) };
        let row = u32::try_from(n / across).expect("a key set has few keys");
        let w = w.max(caps::name_width(built_in_font(), &id));
        keys.push(PlacedKey { id, x, y: MARGIN + row * (h + GAP), w, h });
    }
    keys
}

fn key_set_config(package: &Package) -> Result<KeySetConfig> {
    match package.config()? {
        Some(source) => KeySetScript::new(&source).first_pass().map_err(|e| package.unbuildable(&e)),
        None => Ok(KeySetConfig { panel: Panel { items: Vec::new() }, actions: Vec::new() }),
    }
}

/// The options given for a key set: some are the set's own, and some are each key's.
struct SetOptions<'a> {
    of_set: Arc<Options>,
    given: &'a OptionValues,
}

impl<'a> SetOptions<'a> {
    fn split(given: &'a OptionValues, config: &KeySetConfig) -> Result<Self> {
        let panels: Vec<&Panel> = std::iter::once(&config.panel).chain(config.actions.iter().map(|action| &action.panel)).collect();
        check_options(given, &panels)?;
        Ok(Self { of_set: Arc::new(only(given, &config.panel)), given })
    }

    fn of_key(&self, id: &str, config: &KeySetConfig) -> Options {
        config.action(id).map(|action| only(self.given, &action.panel)).unwrap_or_default()
    }
}

/// The ones that `panel` has.
fn only(given: &OptionValues, panel: &Panel) -> Options {
    let has = |path: &str| panel.options().iter().any(|option| option.path.as_str() == path);
    given.iter().filter(|(path, _)| has(path)).map(|(path, value)| (path.clone(), value.clone())).collect()
}
