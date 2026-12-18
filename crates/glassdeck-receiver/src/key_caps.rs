//! What each key shows: Keyboard's label, or the key the top active key layer places there. The key
//! scanner says Fn and Shift, the host sends the layers, and the keymap file says what keys send.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use anyhow::{Context, Result};
use glassdeck_key_layers::doc::{CheckedDoc, KeyLayersDoc};
use glassdeck_key_layers::{FwLayer, Library, Shown, Slot, Stacks};
use glassdeck_layout::keymap::Keymap;
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH};
use glassdeck_scanner_proto::serial::KeyMask;
use glassdeck_widget::key_set::ShownKey;
use resvg::tiny_skia::Pixmap;

use crate::overlay::{Cap, Face, Labels, Overlay};
use crate::scanner_out::ScannerOut;
use crate::whole_file;
use crate::widgets::Input;
use crate::widgets::Changes;

const SAVED: &str = "key-layers.json";

pub struct KeyCaps {
    /// None when the receiver shows no labels, and so no keys
    labels: Option<Labels>,
    keymap: Keymap,
    doc: Option<CheckedDoc>,
    library: Library,
    stacks: Stacks,
    layer: FwLayer,
    shift: bool,
    shown: Vec<Shown>,
    changes: Arc<Changes>,
    scanner: Arc<ScannerOut>,
    saved: PathBuf,
    /// The widget thread, which runs key sets' scripts, once it's started
    scripts: Option<Sender<Input>>,
    /// The key sets' keys shown, as the widget thread was last told
    scripted: ShownScripts,
    /// Keys down now that a key set answered, by slot, with that key set
    pressed: BTreeMap<usize, String>,
    /// The Controlled layers' names the controller turned on
    controlled: BTreeSet<String>,
    /// The controller and the names it may switch, as the widget thread was last told
    controller: ControllerWanted,
}

/// The theme's controller, by qualified id, and the names of the Controlled layers it switches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerWanted {
    pub package: Option<String>,
    pub names: BTreeSet<String>,
}

/// Shown keys from key set packages, by key set.
pub type ShownScripts = BTreeMap<String, Vec<ShownKey>>;

impl KeyCaps {
    /// The layers kept from last time, drawn over the labels the key layer starts with.
    pub fn start(labels: Option<Labels>, keymap: Keymap, changes: Arc<Changes>, scanner: Arc<ScannerOut>, state: &Path) -> Self {
        let shown = glassdeck_key_layers::view(&[], &keymap, FwLayer::Base, false);
        let mut caps = Self {
            labels,
            keymap,
            doc: None,
            library: Library::new(),
            stacks: Stacks::default(),
            layer: FwLayer::Base,
            shift: false,
            shown,
            changes,
            scanner,
            saved: state.join(SAVED),
            scripts: None,
            scripted: ShownScripts::new(),
            pressed: BTreeMap::new(),
            controlled: BTreeSet::new(),
            controller: ControllerWanted::default(),
        };
        match kept(&caps.saved) {
            Ok(Some(doc)) => caps.use_doc(doc),
            Ok(None) => {}
            Err(e) => eprintln!("error: the kept key layers: {e:#}; showing none until the host sends them"),
        }
        caps
    }

    pub fn follow(&mut self, layer: FwLayer, shift: bool) {
        if (layer, shift) != (self.layer, self.shift) {
            (self.layer, self.shift) = (layer, shift);
            self.redraw();
        }
    }

    /// Shows the host's layers and keeps them for the next start.
    /// From now on, key sets' keys run on the widget thread.
    pub fn run_scripts_on(&mut self, widgets: Sender<Input>) {
        self.scripts = Some(widgets);
        self.scripted.clear();
        self.publish_scripted();
        if let Some(scripts) = &self.scripts
            && self.controller != ControllerWanted::default()
        {
            let _ = scripts.send(Input::Controller(self.controller.clone()));
        }
    }

    /// The controller turned these Controlled layers on, by name, and every other one off.
    pub fn set_controlled(&mut self, names: BTreeSet<String>) {
        if names == self.controlled {
            return;
        }
        self.controlled = names;
        self.redraw();
        self.send_mask();
    }

    /// A key went down or up: the key set whose key is shown there hears it, and its release goes to
    /// the same key set even if what's shown changed.
    pub fn press(&mut self, slot: usize, down: bool) {
        let set = if down { self.placed_set(slot) } else { self.pressed.remove(&slot) };
        let Some(set) = set else { return };
        if let Some(scripts) = &self.scripts {
            let _ = scripts.send(Input::KeyPress { set: set.clone(), slot, down });
        }
        if down {
            self.pressed.insert(slot, set);
        }
    }

    /// The key set whose key is shown on `slot`, if a layer placed one there.
    fn placed_set(&self, slot: usize) -> Option<String> {
        let Some(Shown::Placed(placement)) = self.shown.get(slot) else { return None };
        Some(placement.set.0.clone())
    }

    /// A key set's key drew `picture`; it goes on the cap if the key is still shown there.
    pub fn scripted_drawn(&mut self, set: &str, key: &ShownKey, picture: Pixmap) {
        let Some(labels) = &self.labels else { return };
        let still_shown = matches!(self.shown.get(key.slot), Some(Shown::Placed(p)) if p.set.0 == set && p.key.0 == key.key && p.options == key.options && p.set_options == key.set_options);
        if !still_shown {
            return;
        }
        let name = self.keymap.label(self.layer.keymap_layer(), key.slot);
        let cap = Cap::Placed { name, face: Face::Picture(Arc::new(picture)) };
        for change in Overlay::caps(labels, &[(key.slot, cap)], PANEL_WIDTH as usize, PANEL_HEIGHT as usize) {
            self.changes.put(change);
        }
    }

    /// The key sets' keys shown now, by key set.
    fn shown_scripts(&self) -> ShownScripts {
        let Some(labels) = &self.labels else { return ShownScripts::new() };
        let mut scripts = ShownScripts::new();
        for (slot, shown) in self.shown.iter().enumerate() {
            let Shown::Placed(p) = shown else { continue };
            let Some(size) = Overlay::cap_size(labels, slot, PANEL_WIDTH as usize, PANEL_HEIGHT as usize) else { continue };
            let key = ShownKey { slot, key: p.key.0.clone(), options: p.options.clone(), set_options: p.set_options.clone(), size };
            scripts.entry(p.set.0.clone()).or_default().push(key);
        }
        scripts
    }

    fn publish_scripted(&mut self) {
        let scripted = self.shown_scripts();
        if scripted == self.scripted {
            return;
        }
        if let Some(scripts) = &self.scripts {
            let _ = scripts.send(Input::ShownKeys(scripted.clone()));
        }
        self.scripted = scripted;
    }

    pub fn set_layers(&mut self, payload: &[u8]) -> Result<()> {
        let doc = checked(payload)?;
        if self.doc.as_ref() == Some(&doc) {
            return Ok(());
        }
        whole_file::write(&self.saved, payload).context("keeping the key layers")?;
        self.use_doc(doc);
        Ok(())
    }

    pub fn set_keymap(&mut self, keymap: Keymap) {
        if let Some(labels) = &mut self.labels {
            labels.keymap = keymap.clone();
        }
        self.keymap = keymap;
        if let Some(doc) = self.doc.take() {
            self.use_doc(doc);
        } else {
            self.redraw();
        }
    }

    fn use_doc(&mut self, doc: CheckedDoc) {
        let placed = doc.place(&self.keymap);
        if !placed.unplaced.is_empty() {
            println!("Key layers: no key sends {}, so nothing goes there", placed.unplaced.join(", "));
        }
        let controller = ControllerWanted { package: doc.controller().map(str::to_owned), names: glassdeck_key_layers::controlled_names(&placed.stacks, &placed.library) };
        (self.library, self.stacks, self.doc) = (placed.library, placed.stacks, Some(doc));
        self.redraw();
        self.send_mask();
        self.publish_controller(controller);
    }

    fn send_mask(&self) {
        if let Err(e) = self.scanner.set_mask(self.key_mask()) {
            eprintln!("error: {e:#}");
        }
    }

    /// A new controller starts with every Controlled layer off.
    fn publish_controller(&mut self, wanted: ControllerWanted) {
        if wanted == self.controller {
            return;
        }
        if wanted.package != self.controller.package {
            self.set_controlled(BTreeSet::new());
        }
        if let Some(scripts) = &self.scripts {
            let _ = scripts.send(Input::Controller(wanted.clone()));
        }
        self.controller = wanted;
    }

    /// The Controlled layers that are on now.
    fn controlled_on(&self) -> BTreeSet<glassdeck_key_layers::LayerId> {
        glassdeck_key_layers::controlled_on(&self.stacks, &self.library, &self.controlled)
    }

    /// The keys whose shown placement prevents the default action, on each firmware layer.
    pub fn key_mask(&self) -> KeyMask {
        let on = self.controlled_on();
        let mask = |layer: FwLayer| {
            let active = glassdeck_key_layers::active(self.stacks.on(layer), &self.library, &on)
                .expect("a checked doc's stacks only name layers it has");
            glassdeck_key_layers::mask(&active).0
        };
        KeyMask { layers: [mask(FwLayer::Base), mask(FwLayer::Fn)] }
    }

    fn redraw(&mut self) {
        let on = self.controlled_on();
        let active = glassdeck_key_layers::active(self.stacks.on(self.layer), &self.library, &on)
            .expect("a checked doc's stacks only name layers it has");
        let shown = glassdeck_key_layers::view(&active, &self.keymap, self.layer, self.shift);
        let changed = glassdeck_key_layers::changed(&self.shown, &shown);
        if let Some(labels) = &self.labels {
            let caps: Vec<(usize, Cap)> = changed.iter().map(|&slot| (slot.index(), self.cap(slot, &shown[slot.index()]))).collect();
            for change in Overlay::caps(labels, &caps, PANEL_WIDTH as usize, PANEL_HEIGHT as usize) {
                self.changes.put(change);
            }
        }
        self.shown = shown;
        self.publish_scripted();
    }

    fn cap(&self, slot: Slot, shown: &Shown) -> Cap {
        match shown {
            Shown::Keyboard(label) => Cap::Label(label.clone()),
            Shown::Placed(_) => cap_of(self.keymap.label(self.layer.keymap_layer(), slot.index())),
        }
    }
}

fn kept(path: &Path) -> Result<Option<CheckedDoc>> {
    match std::fs::read(path) {
        Ok(bytes) => checked(&bytes).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn checked(bytes: &[u8]) -> Result<CheckedDoc> {
    let doc: KeyLayersDoc = serde_json::from_slice(bytes).context("reading the key layers")?;
    Ok(doc.check()?)
}

/// A placed key's cap until its key set draws it, with `name` the slot's own label.
fn cap_of(name: String) -> Cap {
    Cap::Placed { name, face: Face::Empty }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::KeyAction;

    const DOC: &str = r#"{
        "layers": {
            "music": { "format": 1, "name": "Music", "sets": { "key_set.local.user.media": {}, "key_set.local.user.shortcuts": {} },
                "slots": { "KC_F8": { "set": "key_set.local.user.media", "key": "play" }, "KC_F9": { "set": "key_set.local.user.shortcuts", "key": "blank" } } },
            "game": { "format": 1, "name": "Game", "sets": { "key_set.local.user.shortcuts": {} },
                "slots": { "KC_F8": { "set": "key_set.local.user.shortcuts", "key": "lock" } } } },
        "stacks": {
            "base": [ { "layer": "music" }, { "layer": "game", "controlled": true } ],
            "fn": [ { "layer": "game" } ] },
        "key_sets": {
            "key_set.local.user.media": { "play": { "title": "Play", "prevents_default": true } },
            "key_set.local.user.shortcuts": { "blank": { "title": "Blank", "prevents_default": true }, "lock": { "title": "Lock", "prevents_default": true } } }
    }"#;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-key-caps-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn slot_of(keymap: &Keymap, code: &str) -> usize {
        keymap.base().iter().position(|a| matches!(a, KeyAction::Key { code: c, .. } if c == code)).unwrap()
    }

    pub(crate) const PLUGIN_DOC: &str = r#"{
        "layers": {
            "keys": { "format": 1, "name": "Keys",
                "sets": { "key_set.local.user.test": { "options": { "account": "a" } } },
                "slots": { "KC_F8": { "set": "key_set.local.user.test", "key": "play", "options": { "color": "red" } } } } },
        "stacks": { "base": [{ "layer": "keys" }] },
        "key_sets": { "key_set.local.user.test": { "play": { "title": "Play", "prevents_default": true } } }
    }"#;

    #[test]
    fn a_key_sets_key_is_run_on_the_widget_thread_and_hears_its_own_release() {
        let folder = scratch("scripted");
        let keymap = Keymap::default_for(Variant::Ansi);
        let labels = Labels { font: glassdeck_widget::built_in_font(), variant: Variant::Ansi, keymap: keymap.clone() };
        let changes = Arc::new(Changes::new(Arc::new(crate::platform::Doorbell::new().unwrap())));
        let mut caps = KeyCaps::start(Some(labels), keymap, changes, Arc::new(ScannerOut::default()), &folder);
        let (widgets, inputs) = std::sync::mpsc::channel();
        caps.run_scripts_on(widgets);
        caps.set_layers(PLUGIN_DOC.as_bytes()).unwrap();
        let f8 = slot_of(&caps.keymap, "KC_F8");

        let Ok(Input::ShownKeys(shown)) = inputs.try_recv() else { panic!("the widget thread hears what's shown") };
        let keys = &shown["key_set.local.user.test"];
        assert_eq!((keys.len(), keys[0].slot, keys[0].key.as_str()), (1, f8, "play"));
        assert_eq!(keys[0].set_options["account"], "a");
        assert!(keys[0].size.0 > 10 && keys[0].size.1 > 10);

        caps.press(f8, true);
        assert!(matches!(inputs.try_recv(), Ok(Input::KeyPress { slot, down: true, .. }) if slot == f8));
        caps.follow(FwLayer::Fn, false);
        assert!(matches!(inputs.try_recv(), Ok(Input::ShownKeys(shown)) if shown.is_empty()), "Fn's stack shows no key set's key");
        caps.press(f8, false);
        assert!(matches!(inputs.try_recv(), Ok(Input::KeyPress { slot, down: false, .. }) if slot == f8), "the release still reaches the key");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn caps(folder: &Path) -> KeyCaps {
        let keymap = Keymap::default_for(Variant::Ansi);
        let changes = Arc::new(Changes::new(Arc::new(crate::platform::Doorbell::new().unwrap())));
        KeyCaps::start(None, keymap, changes, Arc::new(ScannerOut::default()), folder)
    }

    fn placed_key(caps: &KeyCaps, slot: usize) -> Option<&str> {
        match &caps.shown[slot] {
            Shown::Placed(p) => Some(&p.key.0),
            Shown::Keyboard(_) => None,
        }
    }

    #[test]
    fn layers_show_follow_fn_and_come_back_after_a_restart() {
        let folder = scratch("restart");
        let mut caps = caps(&folder);
        let (f8, f9) = (slot_of(&caps.keymap, "KC_F8"), slot_of(&caps.keymap, "KC_F9"));
        assert_eq!(placed_key(&caps, f8), None);
        caps.set_layers(DOC.as_bytes()).unwrap();
        assert_eq!(placed_key(&caps, f8), Some("play"), "the controlled game layer is off");
        assert_eq!(placed_key(&caps, f9), Some("blank"));
        caps.follow(FwLayer::Fn, false);
        assert_eq!(placed_key(&caps, f8), Some("lock"), "Fn's stack has the game layer always on");
        assert_eq!(caps.shown[f9], Shown::Keyboard(caps.keymap.label(1, f9)));
        let mask = caps.key_mask();
        let scripted = |fn_layer, slot| mask.scripted(fn_layer, slot);
        assert_eq!((scripted(false, f8), scripted(false, f9)), (true, true), "Play and Blank prevent");
        assert_eq!((scripted(true, f8), scripted(true, f9)), (true, false), "Lock prevents; Keyboard is stock");

        let restarted = super::tests::caps(&folder);
        assert_eq!(placed_key(&restarted, f8), Some("play"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_bad_doc_is_refused_and_the_shown_keys_stay() {
        let folder = scratch("bad");
        let mut caps = caps(&folder);
        caps.set_layers(DOC.as_bytes()).unwrap();
        let before = caps.shown.clone();
        assert!(caps.set_layers(DOC.replace("\"key\": \"play\"", "\"key\": \"rewind\"").as_bytes()).is_err());
        assert_eq!(caps.shown, before);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_remap_moves_a_key_placed_by_code() {
        let folder = scratch("remap");
        let mut caps = caps(&folder);
        caps.set_layers(DOC.as_bytes()).unwrap();
        let f8 = slot_of(&caps.keymap, "KC_F8");
        let text = include_str!("../../glassdeck-layout/keymaps/default.json").replace("\"KC_F8\"", "\"KC_SWAP\"").replace("\"KC_ESCAPE\"", "\"KC_F8\"").replace("\"KC_SWAP\"", "\"KC_ESCAPE\"");
        let remapped = Keymap::parse(&text, Variant::Ansi).unwrap();
        let moved_to = slot_of(&remapped, "KC_F8");
        assert_ne!(moved_to, f8);
        caps.set_keymap(remapped);
        assert_eq!(placed_key(&caps, moved_to), Some("play"));
        assert_eq!(placed_key(&caps, f8), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
