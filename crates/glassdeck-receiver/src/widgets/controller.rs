//! The theme's controller, on the widget thread: it starts when the host's key layers name one, and
//! what it turns on goes to the key caps.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result};
use glassdeck_proto::ScriptKind;
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_widget::Installed;
use glassdeck_widget::controller::Controller;

use super::outside::Outside;
use crate::key_caps::ControllerWanted;

#[derive(Default)]
pub struct Controllers {
    wanted: ControllerWanted,
    running: Option<Controller>,
    /// The host half's latest value of each state, given again to a controller that starts again
    states: BTreeMap<u16, Vec<u8>>,
}

impl Controllers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the controller `wanted` names, or tells the running one the layers' new names.
    pub fn want(&mut self, wanted: ControllerWanted, packages: &Path, outside: &dyn Outside) {
        let same = wanted.package == self.wanted.package;
        self.wanted = wanted;
        match &mut self.running {
            Some(running) if same => running.rename(self.wanted.names.clone()),
            _ => {
                if !same {
                    self.states.clear();
                }
                self.start(packages, outside);
            }
        }
    }

    /// Starts the controller again if its package was installed or replaced since it started.
    pub fn reload(&mut self, packages: &Path, outside: &dyn Outside) {
        let Some(package) = &self.wanted.package else { return };
        let on_disk = QualifiedId::parse(package).ok().and_then(|id| fs::metadata(packages.join(Board::file_name(&id))).and_then(|m| m.modified()).ok());
        if on_disk != self.running.as_ref().map(|running| running.installed.modified) {
            self.start(packages, outside);
        }
    }

    pub fn message(&mut self, kind: ScriptKind, message: u16, payload: Vec<u8>) {
        if let Some(running) = &mut self.running {
            running.deliver_message(message, &payload);
        }
        if kind == ScriptKind::KeyboardState {
            self.states.insert(message, payload);
        }
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(running) = &mut self.running {
            running.tick(now);
        }
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.running.as_ref().and_then(Controller::next_timer)
    }

    /// Hands the key caps what the controller turned on, if that changed.
    pub fn publish(&mut self, outside: &dyn Outside) {
        if let Some(on) = self.running.as_mut().and_then(Controller::take_on) {
            outside.controlled(on);
        }
    }

    /// A controller that starts turns on only what it turns on itself; one that can't start turns nothing on.
    fn start(&mut self, packages: &Path, outside: &dyn Outside) {
        self.running = None;
        if let Some(package) = &self.wanted.package {
            match open(package, packages) {
                Ok(installed) => {
                    let mut running = Controller::start(installed, self.wanted.names.clone());
                    for (&message, payload) in &self.states {
                        running.deliver_message(message, payload);
                    }
                    self.running = Some(running);
                }
                Err(e) => eprintln!("error: controller {package}: {e:#}"),
            }
        }
        let on = self.running.as_mut().and_then(Controller::take_on).unwrap_or_default();
        outside.controlled(on);
    }
}

/// The installed controller package `package` names.
fn open(package: &str, packages: &Path) -> Result<Installed> {
    let id = QualifiedId::parse(package)?;
    anyhow::ensure!(id.package_type() == PackageType::Controller, "{package} isn't a controller");
    let path = packages.join(Board::file_name(&id));
    let modified = fs::metadata(&path).and_then(|m| m.modified()).with_context(|| format!("{} isn't installed", path.display()))?;
    let package = Board::open(&path)?;
    Ok(Installed { package: Rc::new(package), modified })
}

#[cfg(test)]
mod tests {
    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::{KeyAction, Keymap};
    use glassdeck_package::{BoardPictures, NothingToCompile};

    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::key_caps::KeyCaps;
    use crate::platform::Doorbell;
    use crate::scanner_out::ScannerOut;
    use crate::widgets::Changes;
    use crate::widgets::outside::ReceiverSide;

    const DOC: &str = r#"{
        "layers": {
            "game": { "format": 1, "name": "Game", "sets": { "key_set.local.user.shortcuts": {} },
                "slots": { "KC_F8": { "set": "key_set.local.user.shortcuts", "key": "lock" } } } },
        "stacks": { "base": [ { "layer": "game", "controlled": true } ] },
        "key_sets": { "key_set.local.user.shortcuts": { "lock": { "title": "Lock", "prevents_default": true } } },
        "controller": "controller.local.user.keys"
    }"#;

    fn install(packages: &Path, folder: &Path) {
        let source = folder.join("source");
        fs::create_dir_all(&source).unwrap();
        let manifest = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.keys", "title": "Keys", "version": "1.0.0", "type": "controller", "details": { "format": 1 } }"#;
        fs::write(source.join("manifest.json"), manifest).unwrap();
        fs::write(source.join("keyboard.luau"), r#"bridge.on_focus(function(app) layers.controlled.Game:set_active(app == "Steam") end)"#).unwrap();
        fs::write(source.join("bridge.luau"), "export type focus = KeyboardState<string>").unwrap();
        let deck = glassdeck_package::pack_folder(&source, &folder.join("keys.deck")).unwrap();
        fs::create_dir_all(packages).unwrap();
        deck.write_board(&packages.join(Board::file_name(deck.id())), NothingToCompile, BoardPictures::AsTheyAre).unwrap();
    }

    fn focus(app: &str) -> Vec<u8> {
        let shape = &glassdeck_messages::parse("export type focus = KeyboardState<string>").unwrap().0[0].shape;
        glassdeck_messages::encode(shape, &glassdeck_messages::Value::String(app.into()))
    }

    #[test]
    fn the_host_halfs_message_turns_on_a_controlled_layer_and_a_restart_hears_it_again() {
        let folder = std::env::temp_dir().join(format!("glassdeck-receiver-controller-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let packages = folder.join("packages");
        install(&packages, &folder);
        let keymap = Keymap::default_for(Variant::Ansi);
        let f8 = keymap.base().iter().position(|a| matches!(a, KeyAction::Key { code, .. } if code == "KC_F8")).unwrap();
        let changes = Arc::new(Changes::new(Arc::new(Doorbell::new().unwrap())));
        let scanner = Arc::new(ScannerOut::default());
        let caps = Arc::new(Mutex::new(KeyCaps::start(None, keymap, Arc::clone(&changes), Arc::clone(&scanner), &folder)));
        let outside = &ReceiverSide::for_tests(changes, Arc::clone(&caps), scanner, &folder);
        let (widgets, inputs) = std::sync::mpsc::channel();
        caps.lock().unwrap().run_scripts_on(widgets);
        caps.lock().unwrap().set_layers(DOC.as_bytes()).unwrap();
        let wanted = inputs.try_iter().find_map(|input| match input {
            crate::widgets::Input::Controller(wanted) => Some(wanted),
            _ => None,
        });
        let wanted = wanted.expect("the widget thread hears which controller to run");
        assert_eq!(wanted.names, ["Game".to_owned()].into());
        let scripted = |caps: &Arc<Mutex<KeyCaps>>| caps.lock().unwrap().key_mask().layers[0][f8 / 8] & (1 << (f8 % 8)) != 0;

        let mut controllers = Controllers::new();
        controllers.want(wanted.clone(), &packages, outside);
        assert!(!scripted(&caps), "Game is off until the controller turns it on");
        controllers.message(ScriptKind::KeyboardState, 0, focus("Steam"));
        controllers.publish(outside);
        assert!(scripted(&caps), "Game's Send key takes F8");

        controllers.reload(&packages, outside);
        assert!(scripted(&caps), "nothing changed on disk, so it kept running");
        install(&packages, &folder);
        controllers.reload(&packages, outside);
        assert!(scripted(&caps), "the new copy heard the kept focus state");
        controllers.message(ScriptKind::KeyboardState, 0, focus("Code"));
        controllers.publish(outside);
        assert!(!scripted(&caps));
        fs::remove_dir_all(&folder).unwrap();
    }
}
