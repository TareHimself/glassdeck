//! What each key shows: Keyboard's label, or the key the top active key layer places there. The key
//! scanner says Fn and Shift, the host sends the layers, and the keymap file says what keys send.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use anyhow::{Context, Result};
use glassdeck_key_layers::doc::{CheckedDoc, KeyLayersDoc, Placed};
use glassdeck_key_layers::sub_layers::SubLayersNow;
use glassdeck_key_layers::{FwLayer, LayerId, SetId, Shown, Slot};
use glassdeck_layout::keymap::Keymap;
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH, Variant};
use glassdeck_package::{Board, QualifiedId};
use glassdeck_scanner_proto::serial::KeyMask;
use glassdeck_widget::caps::{Cap, Face, Labels, cap_size};
use glassdeck_widget::keys::{ShownKey, placed_keys};
use resvg::tiny_skia::Pixmap;

use crate::overlay::Overlay;
use crate::scanner_out::ScannerOut;
use crate::unfinished_start::Start;
use crate::whole_file;
use crate::widgets::{Changes, Input};

const SAVED: &str = "key-layers.json";

pub struct KeyCaps {
    /// None when the receiver shows no labels, and so no keys
    labels: Option<Labels>,
    inputs: Inputs,
    /// What the panel, the key scanner and the widget thread were last told
    told: Told,
    /// Keys down now that a package's script answered, by slot, with that package
    pressed: BTreeMap<usize, String>,
    changes: Arc<Changes>,
    scanner: Arc<ScannerOut>,
    /// The widget thread, which runs the scripts
    scripts: Sender<Input>,
    saved: PathBuf,
}

/// Everything that decides what the keys show and do.
struct Inputs {
    keymap: Keymap,
    doc: CheckedDoc,
    /// `doc` on this keyboard's slots
    placed: Placed,
    layer: FwLayer,
    shift: bool,
    /// The Controlled layers' names the controller turned on
    controlled: BTreeSet<String>,
    /// Key sets whose script isn't running, whose keys are Keyboard's own again
    stopped: BTreeSet<SetId>,
    /// What the layers' own scripts last said
    layers: LayersNow,
}

/// What follows from the inputs.
struct Told {
    caps: Vec<Shown>,
    scripted: ShownScripts,
    mask: KeyMask,
    controller: ControllerWanted,
    layers: LayersWanted,
}

/// The theme's controller, by qualified id, and the names of the Controlled layers it switches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerWanted {
    pub package: Option<String>,
    pub names: BTreeSet<String>,
}

/// Which layers' own scripts should run.
#[derive(Clone, Debug, PartialEq)]
pub struct LayersWanted {
    /// Goes up with each change, so an answer to an older one can be told apart
    pub turn: u64,
    pub keyboard: Variant,
    /// Every applied layer that has a script, and whether it's on in the Base or the Fn stack
    pub on: BTreeMap<LayerId, bool>,
}

/// How the layers' own scripts are doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayersNow {
    /// The `LayersWanted` it's about
    pub turn: u64,
    pub running: BTreeMap<LayerId, SubLayersNow>,
    /// Each running layer's run, which its host half goes by
    pub runs: BTreeMap<LayerId, u32>,
    /// Why each layer that failed is off
    pub stopped: BTreeMap<LayerId, String>,
}

/// Shown keys whose script draws them, by its package: a key set, or a layer for its own keys.
pub type ShownScripts = BTreeMap<String, Vec<ShownKey>>;

impl Inputs {
    fn new(keymap: Keymap) -> Self {
        Self { keymap, doc: CheckedDoc::default(), placed: Placed::default(), layer: FwLayer::Base, shift: false, controlled: BTreeSet::new(), stopped: BTreeSet::new(), layers: LayersNow::default() }
    }

    /// `cap_size` is how big a slot's cap is drawn, for the slots that are.
    fn told(&self, cap_size: impl Fn(usize) -> Option<(u32, u32)>) -> Told {
        let Placed { library, stacks, .. } = &self.placed;
        let on = glassdeck_key_layers::controlled_on(stacks, library, &self.controlled);
        let working = stacks.without(&self.layers.stopped.keys().cloned().collect());
        let active = |layer| glassdeck_key_layers::active(working.on(layer), library, &on).expect("a checked doc's stacks only name layers it has");
        let mut caps = glassdeck_key_layers::view(&active(self.layer), &self.keymap, self.layer, self.shift);
        let label = |slot| glassdeck_key_layers::keyboard_label(&self.keymap, self.layer, slot, self.shift);
        let scripted = placed_keys(&caps, self.keymap.variant(), label, cap_size);
        for (slot, cap) in caps.iter_mut().enumerate() {
            if matches!(cap, Shown::Placed(p) if self.stopped.contains(&p.set)) {
                let slot = Slot::new(slot).expect("a slot of the view");
                *cap = Shown::Keyboard(label(slot));
            }
        }
        let mask = |layer| glassdeck_key_layers::mask(&active(layer), &self.stopped).0;
        let controller = ControllerWanted { package: self.doc.controller().map(str::to_owned), names: glassdeck_key_layers::controlled_names(stacks, library) };
        let either_stack: BTreeSet<&LayerId> = [FwLayer::Base, FwLayer::Fn].iter().flat_map(|layer| glassdeck_key_layers::on_top_first(stacks.on(*layer), &on)).map(|entry| &entry.layer).collect();
        let layers = LayersWanted { turn: 0, keyboard: self.keymap.variant(), on: self.doc.scripted().map(|id| (id.clone(), either_stack.contains(id))).collect() };
        Told { caps, scripted, mask: KeyMask { layers: [mask(FwLayer::Base), mask(FwLayer::Fn)] }, controller, layers }
    }

    /// `slot`'s own label, which a placed key's cap has small in its corner.
    fn name(&self, slot: usize) -> String {
        self.keymap.label(self.layer.keymap_layer(), slot)
    }
}

impl KeyCaps {
    /// Drawn over the labels the key layer starts with. The layers kept from last time come back unless
    /// it's a bare start; then they stay kept for the next one.
    pub fn start(labels: Option<Labels>, keymap: Keymap, changes: Arc<Changes>, scanner: Arc<ScannerOut>, scripts: Sender<Input>, state: &Path, start: Start) -> Self {
        let inputs = Inputs::new(keymap);
        let told = inputs.told(|_| None);
        let mut caps = Self { labels, inputs, told, pressed: BTreeMap::new(), changes, scanner, scripts, saved: state.join(SAVED) };
        match start {
            Start::Bare => {}
            Start::Remembered => match kept(&caps.saved) {
                Ok(Some(doc)) => caps.use_doc(doc),
                Ok(None) => {}
                Err(e) => eprintln!("error: reading the saved key layers: {e:#}; showing none until the PC sends them"),
            },
        }
        caps
    }

    pub fn follow(&mut self, layer: FwLayer, shift: bool) {
        if (layer, shift) != (self.inputs.layer, self.inputs.shift) {
            (self.inputs.layer, self.inputs.shift) = (layer, shift);
            self.tell();
        }
    }

    /// The controller turned these Controlled layers on, by name, and every other one off.
    pub fn set_controlled(&mut self, names: BTreeSet<String>) {
        if names != self.inputs.controlled {
            self.inputs.controlled = names;
            self.tell();
        }
    }

    /// The shown key sets whose script isn't running. Their keys are Keyboard's own until it runs again.
    pub fn set_stopped(&mut self, sets: BTreeSet<SetId>) {
        if sets != self.inputs.stopped {
            self.inputs.stopped = sets;
            self.tell();
        }
    }

    /// The layers' own scripts switched or filled sub-layers, or stopped. The layers of those that stopped are
    /// off. What answers an older `LayersWanted` is left: the answer to the latest is on its way.
    pub fn set_layers_now(&mut self, now: LayersNow) {
        if now.turn != self.told.layers.turn || now == self.inputs.layers {
            return;
        }
        self.inputs.layers = now;
        self.place();
        self.tell();
    }

    /// A key went down or up: the package whose key is shown there hears it, and its release goes to
    /// the same one even if what's shown changed.
    pub fn press(&mut self, slot: usize, down: bool) {
        let package = if down { self.placed_by(slot) } else { self.pressed.remove(&slot) };
        let Some(package) = package else { return };
        self.tell_scripts(Input::KeyPress { package: package.clone(), slot, down });
        if down {
            self.pressed.insert(slot, package);
        }
    }

    /// The package whose key is shown on `slot`, if a layer placed one there.
    fn placed_by(&self, slot: usize) -> Option<String> {
        let Some(Shown::Placed(placement)) = self.told.caps.get(slot) else { return None };
        Some(placement.set.0.clone())
    }

    /// A key of `package` drew `picture`; it goes on the cap if the key is still shown there.
    pub fn scripted_drawn(&mut self, package: &str, key: &ShownKey, picture: Pixmap) {
        let still_shown = matches!(self.told.caps.get(key.slot), Some(Shown::Placed(p)) if p.set.0 == package && p.key.0 == key.id && p.options == key.options && p.set_options == key.set_options);
        if still_shown {
            self.draw(&[(key.slot, Cap::Placed { name: self.inputs.name(key.slot), face: Face::Picture(Arc::new(picture)) })]);
        }
    }

    /// Shows the host's layers and keeps them for the next start.
    pub fn set_layers(&mut self, payload: &[u8]) -> Result<()> {
        let doc = checked(payload)?;
        if self.inputs.doc == doc {
            return Ok(());
        }
        whole_file::write(&self.saved, payload).context("saving the key layers")?;
        self.use_doc(doc);
        Ok(())
    }

    pub fn set_keymap(&mut self, keymap: Keymap) {
        if let Some(labels) = &mut self.labels {
            labels.keymap = keymap.clone();
        }
        self.inputs.keymap = keymap;
        self.tell();
    }

    /// A new controller starts with every Controlled layer off.
    fn use_doc(&mut self, doc: CheckedDoc) {
        if doc.controller() != self.inputs.doc.controller() {
            self.inputs.controlled.clear();
        }
        self.inputs.doc = doc;
        self.place();
        let unplaced = &self.inputs.placed.unplaced;
        if !unplaced.is_empty() {
            println!("Key layers: this keyboard has no {}, so nothing shows there", unplaced.join(", "));
        }
        self.tell();
    }

    fn place(&mut self) {
        self.inputs.placed = self.inputs.doc.place(self.inputs.keymap.variant(), &self.inputs.layers.running);
    }

    /// The keys whose shown placement prevents the default action, on each firmware layer.
    #[cfg(test)]
    pub fn key_mask(&self) -> KeyMask {
        self.told.mask
    }

    /// The placed key that shows on `slot`, as its package and id.
    #[cfg(test)]
    pub fn placed_key(&self, slot: usize) -> Option<(&str, &str)> {
        match &self.told.caps[slot] {
            Shown::Placed(placement) => Some((&placement.set.0, &placement.key.0)),
            Shown::Keyboard(_) => None,
        }
    }

    /// Tells the panel, the key scanner and the widget thread what changed for each.
    fn tell(&mut self) {
        let mut next = self.inputs.told(|slot| cap_size(self.labels.as_ref()?.variant, slot, PANEL_WIDTH as usize, PANEL_HEIGHT as usize));
        let layers_changed = next.layers.on != self.told.layers.on || next.layers.keyboard != self.told.layers.keyboard;
        next.layers.turn = self.told.layers.turn + u64::from(layers_changed);
        let before = std::mem::replace(&mut self.told, next);
        let redrawn = glassdeck_key_layers::changed(&before.caps, &self.told.caps);
        self.draw(&redrawn.into_iter().map(|slot| (slot.index(), self.cap(slot.index()))).collect::<Vec<_>>());
        if before.scripted != self.told.scripted {
            self.tell_scripts(Input::ShownKeys(self.told.scripted.clone()));
        }
        if before.controller != self.told.controller {
            self.tell_scripts(Input::Controller(self.told.controller.clone()));
        }
        if layers_changed {
            self.forget_layers_off();
            self.tell_scripts(Input::Layers(self.told.layers.clone()));
        }
        if let Err(e) = self.scanner.set_mask(self.told.mask) {
            eprintln!("error: {e:#}");
        }
    }

    /// A layer that comes on again starts from its defaults, not from what its script had made before.
    fn forget_layers_off(&mut self) {
        let on = &self.told.layers.on;
        self.inputs.layers.running.retain(|layer, _| on.get(layer) == Some(&true));
        self.place();
    }

    /// The widget thread only goes away as the receiver stops.
    fn tell_scripts(&self, input: Input) {
        let _ = self.scripts.send(input);
    }

    fn draw(&self, caps: &[(usize, Cap)]) {
        let Some(labels) = &self.labels else { return };
        for change in Overlay::caps(labels, caps, PANEL_WIDTH as usize, PANEL_HEIGHT as usize) {
            self.changes.put(change);
        }
    }

    /// A placed key's cap is empty until its script draws it.
    fn cap(&self, slot: usize) -> Cap {
        match &self.told.caps[slot] {
            Shown::Keyboard(label) => Cap::Label(label.clone()),
            Shown::Placed(_) => Cap::Placed { name: self.inputs.name(slot), face: Face::Empty },
        }
    }
}

/// The board files of the packages the kept layers run.
pub fn remembered_boards(state: &Path) -> Result<Vec<String>> {
    let Some(doc) = kept(&state.join(SAVED))? else { return Ok(Vec::new()) };
    doc.packages().into_iter().map(|id| Ok(Board::file_name(&QualifiedId::parse(id)?))).collect()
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use glassdeck_layout::key_id::KeyId;

    const DOC: &str = r#"{
        "layers": {
            "layer.local.user.music": { "title": "Music", "details": { "sets": { "key_set.local.user.media": {}, "key_set.local.user.shortcuts": {} },
                "sub_layers": [ { "name": "main", "type": "fixed", "on_by_default": true, "slots": { "F8": { "set": "key_set.local.user.media", "id": "play", "type": "action" }, "F9": { "set": "key_set.local.user.shortcuts", "id": "blank", "type": "action" } } } ] } },
            "layer.local.user.game": { "title": "Game", "details": { "sets": { "key_set.local.user.shortcuts": {} },
                "sub_layers": [ { "name": "main", "type": "fixed", "on_by_default": true, "slots": { "F8": { "set": "key_set.local.user.shortcuts", "id": "lock", "type": "action" } } } ] } } },
        "stacks": {
            "base": [ { "layer": "layer.local.user.music" }, { "layer": "layer.local.user.game", "controlled": true } ],
            "fn": [ { "layer": "layer.local.user.game" } ] },
        "key_sets": {
            "key_set.local.user.media": { "play": { "type": "action", "title": "Play", "prevents_default": true } },
            "key_set.local.user.shortcuts": { "blank": { "type": "action", "title": "Blank", "prevents_default": true }, "lock": { "type": "action", "title": "Lock", "prevents_default": true } } }
    }"#;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-key-caps-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn slot_of(key: &str) -> usize {
        KeyId::parse(key).unwrap().position(Variant::Ansi).unwrap()
    }

    pub(crate) const PLUGIN_DOC: &str = r#"{
        "layers": {
            "layer.local.user.keys": { "title": "Keys", "details": { "sets": { "key_set.local.user.test": { "options": { "account": "a" } } },
                "sub_layers": [ { "name": "main", "type": "fixed", "on_by_default": true, "slots": { "F8": { "set": "key_set.local.user.test", "id": "play", "type": "action", "options": { "color": "red" } } } } ] } } },
        "stacks": { "base": [{ "layer": "layer.local.user.keys" }] },
        "key_sets": { "key_set.local.user.test": { "play": { "type": "action", "title": "Play", "prevents_default": true } } }
    }"#;

    fn labelled_caps(folder: &Path) -> (KeyCaps, std::sync::mpsc::Receiver<Input>) {
        let keymap = Keymap::default_for(Variant::Ansi);
        let labels = Labels { font: glassdeck_widget::built_in_font(), variant: Variant::Ansi, keymap: keymap.clone() };
        let changes = Arc::new(Changes::new(Arc::new(crate::platform::Doorbell::new().unwrap())));
        let (widgets, inputs) = std::sync::mpsc::channel();
        (KeyCaps::start(Some(labels), keymap, changes, Arc::new(ScannerOut::default()), widgets, folder, Start::Remembered), inputs)
    }

    #[test]
    fn a_key_set_hears_what_its_key_is_called_with_and_without_fn() {
        let folder = scratch("called");
        let (mut caps, inputs) = labelled_caps(&folder);
        let both = PLUGIN_DOC.replace(r#""stacks": { "base": [{ "layer": "layer.local.user.keys" }] }"#, r#""stacks": { "base": [{ "layer": "layer.local.user.keys" }], "fn": [{ "layer": "layer.local.user.keys" }] }"#);
        caps.set_layers(both.as_bytes()).unwrap();
        let keymap = Keymap::default_for(Variant::Ansi);
        let f8 = slot_of("F8");
        for (on, layer) in [(None, 0), (Some(FwLayer::Fn), 1), (Some(FwLayer::Base), 0)] {
            if let Some(on) = on {
                caps.follow(on, false);
            }
            let Ok(Input::ShownKeys(shown)) = inputs.try_recv() else { panic!("the key set isn't told") };
            let key = &shown["key_set.local.user.test"][0].on;
            assert_eq!((key.id.as_str(), key.label.as_str()), ("F8", keymap.label(layer, f8).as_str()));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_key_sets_key_is_run_on_the_widget_thread_and_hears_its_own_release() {
        let folder = scratch("scripted");
        let (mut caps, inputs) = labelled_caps(&folder);
        caps.set_layers(PLUGIN_DOC.as_bytes()).unwrap();
        let f8 = slot_of("F8");

        let Ok(Input::ShownKeys(shown)) = inputs.try_recv() else { panic!("the widget thread hears what's shown") };
        let keys = &shown["key_set.local.user.test"];
        assert_eq!((keys.len(), keys[0].slot, keys[0].id.as_str()), (1, f8, "play"));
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
        caps_from(folder, Start::Remembered)
    }

    fn caps_from(folder: &Path, start: Start) -> KeyCaps {
        let keymap = Keymap::default_for(Variant::Ansi);
        let changes = Arc::new(Changes::new(Arc::new(crate::platform::Doorbell::new().unwrap())));
        KeyCaps::start(None, keymap, changes, Arc::new(ScannerOut::default()), std::sync::mpsc::channel().0, folder, start)
    }

    fn placed_key(caps: &KeyCaps, slot: usize) -> Option<&str> {
        caps.placed_key(slot).map(|(_, id)| id)
    }

    #[test]
    fn layers_show_follow_fn_and_come_back_after_a_restart() {
        let folder = scratch("restart");
        let mut caps = caps(&folder);
        let (f8, f9) = (slot_of("F8"), slot_of("F9"));
        assert_eq!(placed_key(&caps, f8), None);
        caps.set_layers(DOC.as_bytes()).unwrap();
        assert_eq!(placed_key(&caps, f8), Some("play"), "the controlled game layer is off");
        assert_eq!(placed_key(&caps, f9), Some("blank"));
        caps.follow(FwLayer::Fn, false);
        assert_eq!(placed_key(&caps, f8), Some("lock"), "Fn's stack has the game layer always on");
        assert_eq!(caps.told.caps[f9], Shown::Keyboard(caps.inputs.keymap.label(1, f9)));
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
        let before = caps.told.caps.clone();
        assert!(caps.set_layers(DOC.replace("\"id\": \"play\"", "\"id\": \"rewind\"").as_bytes()).is_err());
        assert_eq!(caps.told.caps, before);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_remap_leaves_what_a_layer_placed_where_it_is() {
        let folder = scratch("remap");
        let mut caps = caps(&folder);
        caps.set_layers(DOC.as_bytes()).unwrap();
        let f8 = slot_of("F8");
        let text = include_str!("../../glassdeck-layout/keymaps/default.json").replace("\"KC_F8\"", "\"KC_SWAP\"").replace("\"KC_ESCAPE\"", "\"KC_F8\"").replace("\"KC_SWAP\"", "\"KC_ESCAPE\"");
        let remapped = Keymap::parse(&text, Variant::Ansi).unwrap();
        caps.set_keymap(remapped);
        assert_eq!(placed_key(&caps, f8), Some("play"));
        assert_eq!(caps.told.caps[slot_of("Escape")], Shown::Keyboard("F8".into()), "only what Keyboard shows follows the keymap");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_bare_start_shows_no_kept_layers_and_keeps_them_for_the_next() {
        let folder = scratch("bare");
        caps(&folder).set_layers(DOC.as_bytes()).unwrap();
        let mut bare = caps_from(&folder, Start::Bare);
        let f8 = slot_of("F8");
        assert_eq!((placed_key(&bare, f8), bare.key_mask()), (None, KeyMask::default()));
        assert_eq!(placed_key(&caps(&folder), f8), Some("play"), "they're still kept");

        bare.set_layers(DOC.as_bytes()).unwrap();
        assert_eq!(placed_key(&bare, f8), Some("play"), "the host sent them");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn with_controller(id: &str) -> String {
        DOC.replacen("\"stacks\"", &format!("\"controller\": \"controller.local.user.{id}\", \"stacks\""), 1)
    }

    #[test]
    fn the_remembered_packages_are_the_key_sets_and_the_controller() {
        let folder = scratch("remembered");
        assert!(remembered_boards(&folder).unwrap().is_empty());
        caps(&folder).set_layers(with_controller("keys").as_bytes()).unwrap();
        let expected = ["controller.local.user.keys", "key_set.local.user.media", "key_set.local.user.shortcuts"];
        assert_eq!(remembered_boards(&folder).unwrap(), expected.map(|id| Board::file_name(&QualifiedId::parse(id).unwrap())));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_stopped_key_sets_keys_are_keyboards_own_until_it_runs_again() {
        let folder = scratch("stopped");
        let mut caps = caps(&folder);
        caps.set_layers(DOC.as_bytes()).unwrap();
        let (f8, f9) = (slot_of("F8"), slot_of("F9"));
        caps.set_stopped([SetId("key_set.local.user.media".into())].into());
        assert_eq!(caps.told.caps[f8], Shown::Keyboard(caps.inputs.keymap.label(0, f8)));
        assert_eq!((caps.key_mask().scripted(false, f8), caps.key_mask().scripted(false, f9)), (false, true));
        caps.set_stopped(BTreeSet::new());
        assert_eq!(placed_key(&caps, f8), Some("play"));
        assert!(caps.key_mask().scripted(false, f8));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_new_controller_starts_with_every_controlled_layer_off() {
        let folder = scratch("new-controller");
        let mut caps = caps(&folder);
        let doc = |id| with_controller(id).replace("\"controlled\": true", "\"controlled\": true, \"priority\": \"high\"");
        caps.set_layers(doc("one").as_bytes()).unwrap();
        let f8 = slot_of("F8");
        caps.set_controlled(["Game".to_owned()].into());
        assert_eq!(placed_key(&caps, f8), Some("lock"));
        caps.set_layers(doc("two").as_bytes()).unwrap();
        assert_eq!(placed_key(&caps, f8), Some("play"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
