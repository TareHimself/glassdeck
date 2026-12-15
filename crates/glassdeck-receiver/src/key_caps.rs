//! What each key shows: Keyboard's label, or the key the top active key layer places there. The key
//! scanner says Fn and Shift, the host sends the layers, and the keymap file says what keys send.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use glassdeck_key_layers::built_in::BuiltInKey;
use glassdeck_key_layers::doc::{CheckedDoc, KeyLayersDoc};
use glassdeck_key_layers::{FwLayer, Library, Placement, Shown, Slot, Stacks};
use glassdeck_layout::keymap::Keymap;
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH};
use glassdeck_scanner_proto::serial::KeyMask;

use crate::key_icons::Icon;
use crate::overlay::{Cap, Face, Labels, Overlay};
use crate::scanner_out::ScannerOut;
use crate::whole_file;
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
}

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
        (self.library, self.stacks, self.doc) = (placed.library, placed.stacks, Some(doc));
        self.redraw();
        if let Err(e) = self.scanner.set_mask(self.key_mask()) {
            eprintln!("error: {e:#}");
        }
    }

    /// The keys whose shown placement prevents the default action, on each firmware layer.
    pub fn key_mask(&self) -> KeyMask {
        let mask = |layer: FwLayer| {
            let active = glassdeck_key_layers::active(self.stacks.on(layer), &self.library, &BTreeSet::new())
                .expect("a checked doc's stacks only name layers it has");
            glassdeck_key_layers::mask(&active).0
        };
        KeyMask { layers: [mask(FwLayer::Base), mask(FwLayer::Fn)] }
    }

    /// Controlled layers stay off until the theme's controller turns them on.
    fn redraw(&mut self) {
        let active = glassdeck_key_layers::active(self.stacks.on(self.layer), &self.library, &BTreeSet::new())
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
    }

    fn cap(&self, slot: Slot, shown: &Shown) -> Cap {
        match shown {
            Shown::Keyboard(label) => Cap::Label(label.clone()),
            Shown::Placed(placement) => cap_of(placement, self.keymap.label(self.layer.keymap_layer(), slot.index())),
        }
    }
}

fn picture(placement: &Placement) -> Result<resvg::tiny_skia::Pixmap> {
    let png = BuiltInKey::picture(&placement.options).map_err(anyhow::Error::msg)?;
    resvg::tiny_skia::Pixmap::decode_png(&png).context("reading its PNG")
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

/// How a placed key looks, with `name` the slot's own label.
fn cap_of(placement: &Placement, name: String) -> Cap {
    let icon = |icon| Cap::Placed { name: name.clone(), face: Face::Icon(icon) };
    let Some(key) = BuiltInKey::find(&placement.set.0, &placement.key.0) else {
        return Cap::Placed { name, face: Face::Empty };
    };
    match key {
        BuiltInKey::Blank => Cap::Nothing,
        BuiltInKey::Image => match picture(placement) {
            Ok(picture) => Cap::Placed { name, face: Face::Picture(Arc::new(picture)) },
            Err(e) => {
                eprintln!("error: an Image key on {name}: {e:#}");
                Cap::Placed { name, face: Face::Empty }
            }
        },
        BuiltInKey::Send => {
            let label = placement.options.get("label").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
            Cap::Placed { name, face: Face::Text(label) }
        }
        BuiltInKey::Lock => icon(Icon::Lock),
        BuiltInKey::Dim => icon(Icon::Dim),
        BuiltInKey::Bright => icon(Icon::Bright),
        BuiltInKey::Sleep => icon(Icon::Sleep),
        BuiltInKey::Previous => icon(Icon::Previous),
        BuiltInKey::Play => icon(Icon::Play),
        BuiltInKey::Next => icon(Icon::Next),
        BuiltInKey::Mute => icon(Icon::Mute),
        BuiltInKey::VolumeDown => icon(Icon::VolumeDown),
        BuiltInKey::VolumeUp => icon(Icon::VolumeUp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::KeyAction;

    const DOC: &str = r#"{
        "layers": {
            "music": { "format": 1, "name": "Music", "sets": { "media-icons": {}, "builtin": {} },
                "slots": { "KC_F8": { "set": "media-icons", "key": "play" }, "KC_F9": { "set": "builtin", "key": "blank" } } },
            "game": { "format": 1, "name": "Game", "sets": { "builtin": {} },
                "slots": { "KC_F8": { "set": "builtin", "key": "send", "options": { "label": "Go" } } } } },
        "stacks": {
            "base": [ { "layer": "music" }, { "layer": "game", "controlled": true } ],
            "fn": [ { "layer": "game" } ] }
    }"#;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-key-caps-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn slot_of(keymap: &Keymap, code: &str) -> usize {
        keymap.base().iter().position(|a| matches!(a, KeyAction::Key { code: c, .. } if c == code)).unwrap()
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
        assert_eq!(placed_key(&caps, f8), Some("send"), "Fn's stack has the game layer always on");
        assert_eq!(caps.shown[f9], Shown::Keyboard(caps.keymap.label(1, f9)));
        let mask = caps.key_mask();
        let scripted = |fn_layer, slot| mask.scripted(fn_layer, slot);
        assert_eq!((scripted(false, f8), scripted(false, f9)), (false, true), "Play keeps F8's code; Blank prevents");
        assert_eq!((scripted(true, f8), scripted(true, f9)), (true, false), "Send prevents; Keyboard is stock");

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
        assert!(caps.set_layers(DOC.replace("\"play\"", "\"rewind\"").as_bytes()).is_err());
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

    #[test]
    fn built_in_keys_look_as_designed() {
        let placement = |set: &str, key: &str, options: &str| Placement {
            set: glassdeck_key_layers::SetId(set.into()),
            key: glassdeck_key_layers::KeyId(key.into()),
            prevents_default: false,
            options: serde_json::from_str(options).unwrap(),
        };
        assert_eq!(cap_of(&placement("builtin", "blank", "{}"), "F9".into()), Cap::Nothing);
        assert_eq!(cap_of(&placement("builtin", "send", r#"{"label":"Go"}"#), "F8".into()), Cap::Placed { name: "F8".into(), face: Face::Text("Go".into()) });
        assert_eq!(cap_of(&placement("media-icons", "vol-up", "{}"), "F12".into()), Cap::Placed { name: "F12".into(), face: Face::Icon(Icon::VolumeUp) });
        let mut red = resvg::tiny_skia::Pixmap::new(4, 2).unwrap();
        red.fill(resvg::tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        use base64::Engine;
        let png = base64::engine::general_purpose::STANDARD.encode(red.encode_png().unwrap());
        let Cap::Placed { face: Face::Picture(picture), .. } = cap_of(&placement("builtin", "image", &format!(r#"{{"picture":"{png}"}}"#)), "Q".into()) else {
            panic!("an Image key shows its picture")
        };
        assert_eq!((picture.width(), picture.height()), (4, 2));
        assert_eq!(cap_of(&placement("builtin", "image", r#"{"picture":"AAAA"}"#), "Q".into()), Cap::Placed { name: "Q".into(), face: Face::Empty });
    }
}
