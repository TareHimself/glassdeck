//! The key sets' scripts, on the widget thread: one `KeySet` per package whose keys a layer shows.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use fontdue::Font;
use glassdeck_key_layers::SetId;
use glassdeck_package::PackageType;
use glassdeck_widget::PackageScript;
use glassdeck_widget::key_set::KeySet;
use glassdeck_widget::keys::KeySend;

use super::{installed, log_stop};
use super::outside::Outside;
use crate::key_caps::ShownScripts;

#[derive(Default)]
pub struct KeySets {
    shown: ShownScripts,
    running: BTreeMap<String, KeySet>,
    /// What `key_sets_stopped` last said
    told_stopped: BTreeSet<SetId>,
}

impl KeySets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the sets newly shown, from `packages`, and stops the ones no longer shown.
    pub fn show(&mut self, shown: ShownScripts, packages: &Path, outside: &dyn Outside) {
        let gone: Vec<String> = self.running.keys().filter(|set| !shown.contains_key(*set)).cloned().collect();
        for set in gone {
            let mut stopped = self.running.remove(&set).expect("listed from running");
            log_stop(&mut stopped, outside);
            send(stopped.unload(), outside);
        }
        for (set, keys) in &shown {
            if !self.running.contains_key(set) {
                match installed::open(set, PackageType::KeySet, packages) {
                    Ok(installed) => {
                        let started = match outside.blocked_error(&installed.package) {
                            Some(error) => KeySet::blocked(installed, &error),
                            None => KeySet::start(installed, outside.script_log(set).printer()),
                        };
                        self.running.insert(set.clone(), started);
                    }
                    Err(e) => {
                        outside.script_log(set).stopped(format!("{e:#}"));
                        continue;
                    }
                }
            }
            let dropped = self.running.get_mut(set).expect("started above").show(keys.clone());
            outside.script_log(set).dropped_options(&dropped);
        }
        self.shown = shown;
    }

    /// Starts the sets again whose package was installed or replaced since they started.
    pub fn reload(&mut self, packages: &Path, outside: &dyn Outside) {
        let replaced = |(set, running): &(&String, &KeySet)| installed::modified(set, packages) != Some(running.installed().modified);
        let replaced: Vec<String> = self.running.iter().filter(replaced).map(|(set, _)| set.clone()).collect();
        for set in replaced {
            let mut stopped = self.running.remove(&set).expect("listed from running");
            log_stop(&mut stopped, outside);
            send(stopped.unload(), outside);
        }
        self.show(self.shown.clone(), packages, outside);
    }

    pub fn scripts(&mut self) -> impl Iterator<Item = &mut dyn PackageScript> {
        self.running.values_mut().map(|running| running as &mut dyn PackageScript)
    }

    /// The shown sets that can't run or broke.
    fn stopped(&self) -> BTreeSet<SetId> {
        self.shown.keys().filter(|set| self.running.get(*set).is_none_or(|running| running.error().is_some())).cloned().map(SetId).collect()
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

    /// Puts what the keys drew on their caps, and sends what the scripts pressed. A set that stopped
    /// gives its keys back first.
    pub fn publish(&mut self, font: &Font, outside: &dyn Outside) {
        let drawn: Vec<_> = self.running.iter_mut().map(|(set, running)| (set.clone(), running.draw(font))).collect();
        let stopped = self.stopped();
        if stopped != self.told_stopped {
            outside.key_sets_stopped(stopped.clone());
            self.told_stopped = stopped;
        }
        for (set, keys) in drawn {
            for (key, picture) in keys {
                outside.key_drawn(&set, &key, picture);
            }
        }
        send(self.running.values_mut().flat_map(KeySet::take_sends).collect(), outside);
    }
}

pub(super) fn send(sends: Vec<KeySend>, outside: &dyn Outside) {
    for sent in sends {
        outside.send_key(sent);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::Keymap;
    use glassdeck_package::Board;
    use glassdeck_widget::caps::Labels;

    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::key_caps::KeyCaps;
    use crate::scanner_out::ScannerOut;
    use crate::unfinished_start::Start;
    use crate::widgets::outside::ReceiverSide;
    use crate::platform::Doorbell;
    use crate::widgets::{Change, Changes, Input};

    const CONFIG: &str = r##"
        option("account", field.text("b"))
        action("play", "Play", { prevents_default = true }, function()
            option("color", field.text("blue"))
        end)
    "##;

    const SCRIPT: &str = r##"
        local account = ""
        script.on_options(function(options) account = options.account end)
        script.actions.play.on_draw(function(key, ui)
            assert(key.options.color == "red" and account == "a")
            ui:rect({ size = ui.size, fill = color.hex("#ff0000") })
        end)
        script.actions.play.on_pressed(function() keyboard.send(keyboard.keys.PlayPause) end)
    "##;

    fn install(folder: &Path, script: &str) {
        let source = folder.join("source");
        fs::create_dir_all(&source).unwrap();
        let manifest = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.test", "title": "Test", "version": "1.0.0", "type": "key_set", "details": { "format": 1 } }"#;
        fs::write(source.join("manifest.json"), manifest).unwrap();
        fs::write(source.join("keyboard.luau"), script).unwrap();
        fs::write(source.join("config.luau"), CONFIG).unwrap();
        let deck = glassdeck_package::pack_folder(&source, &folder.join("test.deck")).unwrap();
        fs::create_dir_all(folder.join("packages")).unwrap();
        deck.write_board(&folder.join("packages").join(Board::file_name(deck.id())), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
    }

    struct Receiver {
        folder: std::path::PathBuf,
        caps: Arc<Mutex<KeyCaps>>,
        changes: Arc<Changes>,
        outside: ReceiverSide,
        key_sets: KeySets,
    }

    impl Receiver {
        /// With one key of the set running `script` on F8
        fn new(name: &str, script: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glassdeck-receiver-key-sets-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            install(&folder, script);
            let keymap = Keymap::default_for(Variant::Ansi);
            let labels = Labels { font: glassdeck_widget::built_in_font(), variant: Variant::Ansi, keymap: keymap.clone() };
            let changes = Arc::new(Changes::new(Arc::new(Doorbell::new().unwrap())));
            let scanner = Arc::new(ScannerOut::default());
            let (widgets, inputs) = mpsc::channel();
            let caps = Arc::new(Mutex::new(KeyCaps::start(Some(labels), keymap, Arc::clone(&changes), Arc::clone(&scanner), widgets, &folder, Start::Remembered)));
            caps.lock().unwrap().set_layers(crate::key_caps::tests::PLUGIN_DOC.as_bytes()).unwrap();
            let Ok(Input::ShownKeys(shown)) = inputs.try_recv() else { panic!("shown keys") };
            changes.take();
            let outside = ReceiverSide::for_tests(Arc::clone(&changes), Arc::clone(&caps), scanner, &folder);
            let mut key_sets = KeySets::new();
            key_sets.show(shown, &folder.join("packages"), &outside);
            Self { folder, caps, changes, outside, key_sets }
        }

        fn publish(&mut self) {
            self.key_sets.publish(glassdeck_widget::built_in_font(), &self.outside);
        }

        fn masked(&self) -> bool {
            self.caps.lock().unwrap().key_mask() != Default::default()
        }
    }

    impl Drop for Receiver {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_shown_keys_drawing_lands_on_its_cap() {
        let mut receiver = Receiver::new("drawing", SCRIPT);
        receiver.publish();
        let drawn = receiver.changes.take();
        assert_eq!(drawn.len(), 1, "the one shown key's cap");
        let Change::Label { pixels, .. } = &drawn[0] else { panic!("a cap") };
        assert!(pixels.contains(&0xFFFF_0000), "the script's red is on it");
    }

    #[test]
    fn a_set_that_breaks_gives_its_keys_back_until_its_replaced() {
        let mut receiver = Receiver::new("breaks", "script.actions.play.on_pressed(function() error('broke') end)");
        let slot = receiver.key_sets.shown.values().next().unwrap()[0].slot;
        receiver.publish();
        assert!(receiver.masked());

        receiver.key_sets.press("key_set.local.user.test", slot, true);
        receiver.publish();
        assert!(!receiver.masked(), "the key does what Keyboard's does");

        let packages = receiver.folder.join("packages");
        receiver.key_sets.reload(&packages, &receiver.outside);
        receiver.publish();
        assert!(!receiver.masked(), "the same package isn't tried again");

        install(&receiver.folder, SCRIPT);
        receiver.key_sets.reload(&packages, &receiver.outside);
        receiver.publish();
        assert!(receiver.masked());
    }
}
