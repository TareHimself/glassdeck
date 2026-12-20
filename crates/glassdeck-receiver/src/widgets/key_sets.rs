//! The key sets' scripts, on the widget thread: one `KeySet` per package whose keys a layer shows.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use fontdue::Font;
use glassdeck_layout::usage::SendUsage;
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_scanner_proto::serial::{SendKey, SentKey};
use glassdeck_widget::Installed;
use glassdeck_widget::key_set::{KeySend, KeySet};

use crate::key_caps::{KeyCaps, ShownScripts};
use crate::scanner_out::ScannerOut;

pub struct KeySets {
    caps: Arc<Mutex<KeyCaps>>,
    scanner: Arc<ScannerOut>,
    shown: ShownScripts,
    running: BTreeMap<String, KeySet>,
}

impl KeySets {
    pub fn new(caps: Arc<Mutex<KeyCaps>>, scanner: Arc<ScannerOut>) -> Self {
        Self { caps, scanner, shown: ShownScripts::new(), running: BTreeMap::new() }
    }

    /// Starts the sets newly shown, from `packages`, and stops the ones no longer shown.
    pub fn show(&mut self, shown: ShownScripts, packages: &Path) {
        let gone: Vec<String> = self.running.keys().filter(|set| !shown.contains_key(*set)).cloned().collect();
        for set in gone {
            let stopped = self.running.remove(&set).expect("listed from running");
            self.send(stopped.unload());
        }
        for (set, keys) in &shown {
            if !self.running.contains_key(set) {
                match open(set, packages) {
                    Ok(installed) => {
                        self.running.insert(set.clone(), KeySet::start(installed));
                    }
                    Err(e) => {
                        eprintln!("error: key set {set}: {e:#}");
                        continue;
                    }
                }
            }
            self.running.get_mut(set).expect("started above").show(keys.clone());
        }
        self.shown = shown;
    }

    /// Stops every set and starts them again from `packages`, as after an install.
    pub fn reload(&mut self, packages: &Path) {
        let shown = std::mem::take(&mut self.shown);
        self.show(ShownScripts::new(), packages);
        self.show(shown, packages);
    }

    pub fn press(&mut self, set: &str, slot: usize, down: bool) {
        if let Some(running) = self.running.get_mut(set) {
            running.press(slot, down);
        }
    }

    pub fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) {
        for running in self.running.values_mut() {
            running.tick(now, frame_dt);
        }
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.running.values().filter_map(KeySet::next_timer).min()
    }

    pub fn wants_frame(&self) -> bool {
        self.running.values().any(KeySet::wants_frame)
    }

    /// Puts what the keys drew on their caps, and sends what the scripts pressed.
    pub fn publish(&mut self, font: &Font) {
        let mut sends = Vec::new();
        for (set, running) in &mut self.running {
            let drawn = running.draw(font);
            if !drawn.is_empty() {
                let mut caps = self.caps.lock().expect("key caps poisoned");
                for (key, picture) in drawn {
                    caps.scripted_drawn(set, &key, picture);
                }
            }
            sends.extend(running.take_sends());
        }
        self.send(sends);
    }

    fn send(&self, sends: Vec<KeySend>) {
        for KeySend { usage, down } in sends {
            let key = match usage {
                SendUsage::Key(key) => SentKey::Keyboard(key),
                SendUsage::Consumer(usage) => SentKey::Consumer(usage),
            };
            if let Err(e) = self.scanner.send(SendKey { key, down }) {
                eprintln!("error: {e:#}");
            }
        }
    }
}

/// The installed key set package `set` names.
fn open(set: &str, packages: &Path) -> Result<Installed> {
    let id = QualifiedId::parse(set)?;
    anyhow::ensure!(id.package_type() == PackageType::KeySet, "{set} isn't a key set");
    let path = packages.join(Board::file_name(&id));
    let modified = fs::metadata(&path).and_then(|m| m.modified()).with_context(|| format!("{} isn't installed", path.display()))?;
    let package = Board::open(&path)?;
    Ok(Installed { package: Rc::new(package), modified })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::Keymap;

    use super::*;
    use crate::overlay::Labels;
    use crate::platform::Doorbell;
    use crate::widgets::{Change, Changes, Input};

    const CONFIG: &str = r##"
        option("account", field.text("b"))
        key("play", "Play", { prevents_default = true }, function()
            option("color", field.text("blue"))
        end)
    "##;

    const SCRIPT: &str = r##"
        local account = ""
        script.on_options(function(options) account = options.account end)
        script.keys.play.on_draw(function(key, ui)
            assert(key.options.color == "red" and account == "a")
            ui:rect({ size = ui.size, fill = color.hex("#ff0000") })
        end)
        script.keys.play.on_pressed(function() script.send("KC_MEDIA_PLAY_PAUSE") end)
    "##;

    fn install(folder: &Path) {
        let source = folder.join("source");
        fs::create_dir_all(&source).unwrap();
        let manifest = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.test", "title": "Test", "version": "1.0.0", "type": "key_set", "details": { "format": 1 } }"#;
        fs::write(source.join("manifest.json"), manifest).unwrap();
        fs::write(source.join("keyboard.luau"), SCRIPT).unwrap();
        fs::write(source.join("config.luau"), CONFIG).unwrap();
        let deck = glassdeck_package::pack_folder(&source, &folder.join("test.deck")).unwrap();
        fs::create_dir_all(folder.join("packages")).unwrap();
        deck.write_board(&folder.join("packages").join(Board::file_name(deck.id())), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
    }

    #[test]
    fn a_shown_keys_drawing_lands_on_its_cap() {
        let folder = std::env::temp_dir().join(format!("glassdeck-receiver-key-sets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        install(&folder);
        let keymap = Keymap::default_for(Variant::Ansi);
        let labels = Labels { font: glassdeck_widget::built_in_font(), variant: Variant::Ansi, keymap: keymap.clone() };
        let changes = Arc::new(Changes::new(Arc::new(Doorbell::new().unwrap())));
        let scanner = Arc::new(ScannerOut::default());
        let caps = Arc::new(Mutex::new(KeyCaps::start(Some(labels), keymap, Arc::clone(&changes), Arc::clone(&scanner), &folder)));
        let (widgets, inputs) = mpsc::channel();
        caps.lock().unwrap().run_scripts_on(widgets);
        caps.lock().unwrap().set_layers(crate::key_caps::tests::PLUGIN_DOC.as_bytes()).unwrap();
        let Ok(Input::ShownKeys(shown)) = inputs.try_recv() else { panic!("shown keys") };
        changes.take();

        let mut key_sets = KeySets::new(Arc::clone(&caps), scanner);
        key_sets.show(shown, &folder.join("packages"));
        key_sets.publish(glassdeck_widget::built_in_font());
        let drawn = changes.take();
        assert_eq!(drawn.len(), 1, "the one shown key's cap");
        let Change::Label { pixels, .. } = &drawn[0] else { panic!("a cap") };
        assert!(pixels.contains(&0xFFFF_0000), "the script's red is on it");
        fs::remove_dir_all(&folder).unwrap();
    }
}
