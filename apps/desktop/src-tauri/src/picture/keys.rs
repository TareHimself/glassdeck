//! The keyboard's plain keys, and every key of one key set.

use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use glassdeck_key_layers::Options;
use glassdeck_layout::keymap::Keymap;
use glassdeck_luau::options::{KeySetConfig, KeySetScript, Panel};
use glassdeck_mcp::OptionValues;
use glassdeck_widget::built_in_font;
use glassdeck_widget::caps::{self, Cap, DrawnCap, Labels};
use glassdeck_widget::key_set::{RunningSet, declare};
use glassdeck_widget::keys::ShownKey;

use super::presses::KeyChange;
use super::request::{Package, check_options};
use super::running_keys::RunningKeys;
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

pub fn labels() -> Labels {
    Labels { font: built_in_font(), variant: LAYOUT, keymap: keymap() }
}

/// Every key of the keyboard with its own label.
pub fn plain() -> Vec<Layer> {
    let labels = labels();
    caps::draw(&labels, &caps::base_caps(&labels), PANEL.0 as usize, PANEL.1 as usize).iter().map(|cap| layer_of(cap, 0, 0)).collect()
}

pub fn layer_of(cap: &DrawnCap, x: u32, y: u32) -> Layer {
    Layer::from_argb(cap.x + x, cap.y + y, (cap.w, cap.h), &cap.pixels)
}

/// Every key of one key set side by side, each with its id.
pub struct KeySheet {
    running: RunningKeys<RunningSet>,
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
        let mut running = RunningKeys::set(installed, &studio.log);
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
        self.running.tick(moment.now);
        self.running.draw();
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
