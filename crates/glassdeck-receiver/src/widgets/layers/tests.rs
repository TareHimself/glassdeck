//! Layers with a script on a whole receiver: the host's key layers go in, and the keys that show and the
//! keys sent to the PC come out.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use glassdeck_key_layers::FwLayer;
use glassdeck_layout::key_id::KeyId;
use glassdeck_layout::keymap::Keymap;
use glassdeck_package::Board;
use glassdeck_scanner_proto::serial::{HostMessage, SendKey, SentKey};
use glassdeck_widget::caps::Labels;
use serde_json::{Value, json};

use super::*;
use crate::key_caps::KeyCaps;
use crate::platform::Doorbell;
use crate::scanner_out::ScannerOut;
use crate::scanner_out::tests::Wire;
use crate::script_log::ScriptLog;
use crate::unfinished_start::Start;
use crate::widgets::outside::ReceiverSide;
use crate::widgets::{Changes, Host, Input, Scripts};

const GAME: &str = "layer.local.user.game";
const CONFIG: &str = r#"
    action("label", "Label", { prevents_default = true }, function() option("text", field.text("")) end)
    action("next", "Next", { prevents_default = true })
"#;
const BRIDGE: &str = "export type mode = KeyboardState<string>";

struct Keyboard {
    folder: PathBuf,
    host: Host,
    inputs: Receiver<Input>,
    caps: Arc<Mutex<KeyCaps>>,
    log: Arc<ScriptLog>,
    wire: Wire,
    /// The key layers' doc, as the host sends it
    doc: Value,
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Two fixed sub-layers with Media's keys on F8 and F9, and a dynamic one on top.
fn game() -> Value {
    let media = |id: &str| json!({ "set": "key_set.local.user.media", "id": id, "type": "action" });
    json!({ "format": 1, "sets": { "key_set.local.user.media": {} }, "sub_layers": [
        { "name": "binds", "type": "dynamic", "on_by_default": true },
        { "name": "main", "type": "fixed", "on_by_default": true, "slots": { "F8": media("play") } },
        { "name": "combat", "type": "fixed", "on_by_default": false, "slots": { "F8": media("stop"), "F9": media("next") } },
    ] })
}

fn install(folder: &Path, id: &str, kind: &str, details: &Value, files: &[(&str, &str)]) {
    let source = folder.join("source");
    let _ = fs::remove_dir_all(&source);
    fs::create_dir_all(&source).unwrap();
    let manifest = json!({ "format": 1, "api": "0.3.0", "id": id, "title": id, "version": "1.0.0", "type": kind, "details": details });
    fs::write(source.join("manifest.json"), manifest.to_string()).unwrap();
    for (file, text) in files {
        fs::write(source.join(file), text).unwrap();
    }
    let deck = glassdeck_package::pack_folder(&source, &folder.join("one.deck")).unwrap();
    fs::create_dir_all(folder.join("packages")).unwrap();
    let board = folder.join("packages").join(Board::file_name(deck.id()));
    let _ = fs::remove_file(&board);
    deck.write_board(&board, glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
}

impl Keyboard {
    /// With one layer, Game, whose script is `script`, on in Base
    fn new(name: &str, script: &str) -> Self {
        let mut keyboard = Self::empty(name);
        keyboard.install_layer("local.user.game", &game(), script);
        keyboard.apply();
        keyboard
    }

    fn empty(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("glassdeck-receiver-layers-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let media = r#"action("play", "Play", { prevents_default = true }) action("stop", "Stop", { prevents_default = true }) action("next", "Next", { prevents_default = true })"#;
        install(&folder, "local.user.media", "key_set", &json!({ "format": 1 }), &[("config.luau", media), ("keyboard.luau", "")]);
        let keymap = Keymap::default_for(Variant::Ansi);
        let labels = Labels { font: glassdeck_widget::built_in_font(), variant: Variant::Ansi, keymap: keymap.clone() };
        let changes = Arc::new(Changes::new(Arc::new(Doorbell::new().unwrap())));
        let (scanner, wire, log) = (Arc::new(ScannerOut::default()), Wire::default(), Arc::<ScriptLog>::default());
        scanner.connected(Box::new(wire.clone())).unwrap();
        let (scripts, inputs) = std::sync::mpsc::channel();
        let caps = Arc::new(Mutex::new(KeyCaps::start(Some(labels), keymap, Arc::clone(&changes), Arc::clone(&scanner), scripts, &folder, Start::Remembered)));
        let outside = ReceiverSide { script_log: Arc::clone(&log), ..ReceiverSide::for_tests(changes, Arc::clone(&caps), scanner, &folder) };
        let config = Scripts { packages: folder.join("packages"), font: glassdeck_widget::built_in_font(), drawing: glassdeck_widget::Drawing::Cpu };
        let host = Host::new(config, Vec::new(), Box::new(outside));
        let actions = |ids: &[&str]| ids.iter().map(|id| ((*id).to_owned(), json!({ "type": "action", "title": id, "prevents_default": true }))).collect::<serde_json::Map<_, _>>();
        let doc = json!({ "layers": {}, "stacks": { "base": [] }, "key_sets": { "key_set.local.user.media": actions(&["play", "stop", "next"]) } });
        Self { folder, host, inputs, caps, log, wire, doc }
    }

    /// Puts it in Base under the ones there are; `apply` shows it.
    fn install_layer(&mut self, id: &str, details: &Value, script: &str) {
        self.install_script(id, details, script);
        let id = format!("layer.{id}");
        self.doc["layers"][&id] = json!({ "title": id, "details": details, "scripted": true });
        self.doc["stacks"]["base"].as_array_mut().unwrap().push(json!({ "layer": id }));
    }

    fn install_script(&self, id: &str, details: &Value, script: &str) {
        install(&self.folder, id, "layer", details, &[("config.luau", CONFIG), ("keyboard.luau", script), ("host.luau", ""), ("bridge.luau", BRIDGE)]);
    }

    fn apply(&mut self) {
        self.caps.lock().unwrap().set_layers(self.doc.to_string().as_bytes()).unwrap();
        self.settle();
    }

    /// Handles inputs and draws until nothing more comes of it, as the widget thread does.
    fn settle(&mut self) {
        loop {
            let mut heard = false;
            while let Ok(input) = self.inputs.try_recv() {
                self.host.handle(input);
                heard = true;
            }
            self.host.publish();
            self.host.log_stops();
            if !heard {
                return;
            }
        }
    }

    fn press(&mut self, key: &str) {
        self.caps.lock().unwrap().press(slot(key), true);
        self.settle();
    }

    fn release(&mut self, key: &str) {
        self.caps.lock().unwrap().press(slot(key), false);
        self.settle();
    }

    fn follow(&mut self, layer: FwLayer) {
        self.caps.lock().unwrap().follow(layer, false);
        self.settle();
    }

    /// Whether Game is in Base's stack
    fn turn(&mut self, on: bool) {
        self.doc["stacks"]["base"] = if on { json!([{ "layer": GAME }]) } else { json!([]) };
        self.apply();
    }

    /// The placed key that shows on `key`, as `<package's last name> <its id>`
    fn on(&self, key: &str) -> String {
        let caps = self.caps.lock().unwrap();
        caps.placed_key(slot(key)).map_or_else(String::new, |(package, id)| format!("{} {id}", package.rsplit('.').next().unwrap()))
    }

    fn log(&self) -> Vec<String> {
        self.log.of(GAME).waiting_lines().into_iter().map(|line| line.strip_prefix("layer.local.user.").unwrap_or(&line).to_owned()).collect()
    }

    fn printed(&self) -> Vec<String> {
        self.log().iter().filter_map(|line| line.split_once(" Print ")).map(|(_, text)| text.to_owned()).filter(|text| !text.starts_with("Started in")).collect()
    }

    /// The run the host is told this layer has
    fn run_of(&self, layer: &str) -> u32 {
        self.host.layers.now.runs[&LayerId(layer.into())]
    }

    /// `host.luau` sends that run's layer the state `mode`.
    fn hear(&mut self, run: u32, mode: &str) {
        let shape = &glassdeck_messages::parse(BRIDGE).unwrap().0[0].shape;
        let payload = glassdeck_messages::encode(shape, &glassdeck_messages::Value::String(mode.into()));
        self.host.handle(Input::LayerMessage { run, message: 0, payload });
        self.settle();
    }

    /// Why Game is off, as the host is told
    fn stopped(&self) -> Option<String> {
        self.host.layers.now.stopped.get(&LayerId(GAME.into())).cloned()
    }

    /// The keys sent to the PC since the last time, as usage and whether it went down
    fn sent(&self) -> Vec<(u8, bool)> {
        let key = |message| match message {
            HostMessage::Send(SendKey { key: SentKey::Keyboard(usage), down }) => Some((usage, down)),
            _ => None,
        };
        self.wire.messages().into_iter().filter_map(key).collect()
    }
}

fn slot(key: &str) -> usize {
    KeyId::parse(key).unwrap().position(Variant::Ansi).unwrap()
}

#[test]
fn a_layers_script_turns_its_sub_layers_on_and_off_by_name() {
    let mut keyboard = Keyboard::new("by-name", r#"
        sublayers.binds:set_keys({ N = { id = "label" } })
        script.actions.label.on_pressed(function()
            sublayers.combat:set_active(not sublayers.combat.active)
            sublayers.main:set_active(not sublayers.combat.active)
        end)
    "#);
    assert_eq!((keyboard.on("F8"), keyboard.on("F9")), ("media play".into(), String::new()));
    keyboard.press("N");
    assert_eq!((keyboard.on("F8"), keyboard.on("F9")), ("media stop".into(), "media next".into()));
    keyboard.press("N");
    assert_eq!((keyboard.on("F8"), keyboard.on("F9")), ("media play".into(), String::new()));
}

#[test]
fn another_order_changes_which_sub_layer_is_on_top_and_the_script_still_works() {
    let script = r#"
        sublayers.binds:set_keys({ N = { id = "label" } })
        script.actions.label.on_pressed(function() sublayers.combat:set_active(true) end)
    "#;
    let mut keyboard = Keyboard::new("order", script);
    keyboard.press("N");
    assert_eq!((keyboard.on("F8"), keyboard.on("F9")), ("media play".into(), "media next".into()), "main is over combat");

    let mut moved = game();
    moved["sub_layers"].as_array_mut().unwrap().swap(1, 2);
    keyboard.install_script("local.user.game", &moved, script);
    keyboard.doc["layers"][GAME]["details"] = moved;
    let packages = keyboard.folder.join("packages");
    keyboard.host.layers.reload(&packages, &*keyboard.host.outside);
    keyboard.apply();
    keyboard.release("N");
    keyboard.press("N");
    assert_eq!((keyboard.on("F8"), keyboard.on("F9")), ("media stop".into(), "media next".into()), "combat is over main");
}

#[test]
fn a_layers_script_cant_reach_another_layer_or_its_sub_layers() {
    for (name, script) in [("other-layer", "layers.controlled.Music:set_active(true)"), ("other-sub-layer", "sublayers.playing:set_active(true)")] {
        let mut keyboard = Keyboard::empty(name);
        let music = json!({ "format": 1, "sub_layers": [{ "name": "playing", "type": "dynamic", "on_by_default": false }] });
        keyboard.install_layer("local.user.music", &music, r#"sublayers.playing:set_keys({ F7 = { id = "label" } })"#);
        keyboard.install_layer("local.user.game", &game(), script);
        keyboard.apply();
        assert!(keyboard.stopped().is_some(), "{script} is an error");
        assert_eq!(keyboard.on("F7"), "", "{script} changed the other layer");
    }
}

#[test]
fn two_layers_with_scripts_and_a_controller_work_together() {
    let mut keyboard = Keyboard::empty("together");
    let music = json!({ "format": 1, "sub_layers": [{ "name": "playing", "type": "dynamic", "on_by_default": true }] });
    keyboard.install_layer("local.user.music", &music, r#"sublayers.playing:set_keys({ F7 = { id = "label" } })"#);
    keyboard.install_layer("local.user.game", &game(), r#"sublayers.binds:set_keys({ N = { id = "next" } })"#);
    let controller = r#"script.every(1, function() layers.controlled["layer.local.user.game"]:set_active(true) end)"#;
    install(&keyboard.folder, "local.user.switcher", "controller", &json!({ "format": 1 }), &[("keyboard.luau", controller)]);
    keyboard.doc["controller"] = json!("controller.local.user.switcher");
    keyboard.doc["stacks"]["base"][1]["controlled"] = json!(true);
    keyboard.apply();
    assert_eq!((keyboard.on("F7"), keyboard.on("N")), ("music label".into(), String::new()), "the controller hasn't turned Game on");
    keyboard.host.controllers.tick(Instant::now() + Duration::from_secs(2));
    keyboard.settle();
    keyboard.settle();
    assert_eq!((keyboard.on("F7"), keyboard.on("N")), ("music label".into(), "game next".into()));
}

#[test]
fn a_layer_without_key_sets_shows_its_scripts_own_keys_and_reacts_to_them() {
    let mut keyboard = Keyboard::empty("own-keys");
    let details = json!({ "format": 1, "sub_layers": [{ "name": "binds", "type": "dynamic", "on_by_default": true }] });
    keyboard.install_layer("local.user.game", &details, r#"
        sublayers.binds:set_keys({ N = { id = "label", options = { text = "Gear" } } })
        script.actions.label.on_pressed(function(key) print("pressed", key.id, key.options.text) end)
        script.actions.label.on_released(function(key) print("released", key.id) end)
    "#);
    keyboard.apply();
    assert_eq!(keyboard.on("N"), "game label");
    keyboard.press("N");
    keyboard.release("N");
    assert_eq!(keyboard.printed(), ["pressed\tN\tGear", "released\tN"]);
}

#[test]
fn a_script_replaces_all_the_keys_of_a_dynamic_sub_layer_while_it_runs() {
    let mut keyboard = Keyboard::new("replaces", r#"
        sublayers.binds:set_keys({ N = { id = "label" }, M = { id = "label" } })
        script.actions.label.on_pressed(function() sublayers.binds:set_keys({ M = { id = "next" }, F8 = { id = "label" } }) end)
        script.actions.next.on_pressed(function() sublayers.binds:set_keys({}) end)
    "#);
    let keys = |keyboard: &Keyboard| ["N", "M", "F8"].map(|key| keyboard.on(key));
    assert_eq!(keys(&keyboard), ["game label", "game label", "media play"]);
    keyboard.press("N");
    assert_eq!(keys(&keyboard), ["", "game next", "game label"], "all its keys are the new ones, over the fixed one's");
    keyboard.press("M");
    assert_eq!(keys(&keyboard), ["", "", "media play"]);
}

#[test]
fn a_key_this_keyboard_lacks_is_skipped_and_the_script_goes_on() {
    let keyboard = Keyboard::new("numpad", r#"
        for _ = 1, 2 do sublayers.binds:set_keys({ Numpad8 = { id = "label" }, N = { id = "label" } }) end
        print("went on")
    "#);
    assert_eq!(keyboard.on("N"), "game label");
    assert_eq!(keyboard.printed(), ["this keyboard has no Numpad8, so set_keys leaves it out", "went on"]);
}

#[test]
fn a_script_starts_from_the_top_each_time_its_layer_is_turned_on() {
    let mut keyboard = Keyboard::new("from-the-top", r#"
        print("started", sublayers.main.active, sublayers.combat.active)
        local presses = 0
        script.actions.label.on_pressed(function()
            presses += 1
            print("press", presses)
            sublayers.combat:set_active(true)
        end)
        sublayers.binds:set_keys({ N = { id = "label" } })
    "#);
    keyboard.press("N");
    keyboard.release("N");
    assert_eq!(keyboard.on("F9"), "media next");
    keyboard.turn(false);
    assert_eq!((keyboard.on("N"), keyboard.on("F9")), (String::new(), String::new()));
    keyboard.turn(true);
    assert_eq!((keyboard.on("N"), keyboard.on("F9")), ("game label".into(), String::new()), "its sub-layers are back to their defaults");
    keyboard.press("N");
    assert_eq!(keyboard.printed(), ["started\ttrue\tfalse", "press\t1", "started\ttrue\tfalse", "press\t1"]);
}

#[test]
fn turning_a_layer_off_runs_on_unload_and_lets_its_held_keys_go() {
    let mut keyboard = Keyboard::new("off", r#"
        script.actions.label.on_pressed(function() keyboard.hold(keyboard.keys.LeftShift) end)
        script.on_unload(function() print("bye") end)
        script.every(0.01, function() print("still here") end)
        sublayers.binds:set_keys({ N = { id = "label" } })
    "#);
    keyboard.press("N");
    assert_eq!(keyboard.sent(), [(0xe1, true)]);
    keyboard.turn(false);
    assert_eq!(keyboard.sent(), [(0xe1, false)]);
    keyboard.host.tick(Instant::now() + Duration::from_secs(5));
    keyboard.settle();
    assert_eq!(keyboard.printed(), ["bye"], "nothing of it runs after that");
}

#[test]
fn holding_fn_neither_stops_nor_restarts_a_layers_script() {
    let mut keyboard = Keyboard::new("fn", r#"
        print("started")
        script.on_unload(function() print("bye") end)
        sublayers.binds:set_keys({ N = { id = "label" } })
    "#);
    keyboard.follow(FwLayer::Fn);
    assert_eq!(keyboard.on("N"), "", "Game is only in Base");
    keyboard.follow(FwLayer::Base);
    assert_eq!(keyboard.on("N"), "game label");
    assert_eq!(keyboard.printed(), ["started"]);
}

#[test]
fn a_failing_script_turns_its_layer_off_until_the_layer_is_changed() {
    let breaks = r#"
        sublayers.binds:set_keys({ N = { id = "label" }, F7 = { id = "label" } })
        script.actions.label.on_pressed(function() keyboard.hold(keyboard.keys.LeftShift) error("broke") end)
    "#;
    let mut keyboard = Keyboard::new("fails", breaks);
    let below = json!({ "format": 1, "sub_layers": [{ "name": "all", "type": "dynamic", "on_by_default": true }] });
    keyboard.install_layer("local.user.below", &below, r#"sublayers.all:set_keys({ N = { id = "next" } })"#);
    keyboard.apply();
    assert_eq!((keyboard.on("N"), keyboard.on("F8")), ("game label".into(), "media play".into()));

    keyboard.press("N");
    assert_eq!(keyboard.stopped().as_deref(), Some("keyboard.luau:3: broke"));
    assert_eq!(keyboard.log().iter().filter(|line| line.contains("Error") && line.contains("broke")).count(), 1);
    assert_eq!(["N", "F7", "F8"].map(|key| keyboard.on(key)), ["below next", "", ""], "the layer below shows, and none of its own keys");
    assert_eq!(keyboard.sent(), [(0xe1, true), (0xe1, false)]);

    keyboard.doc["stacks"]["base"][0]["priority"] = json!("high");
    keyboard.apply();
    let packages = keyboard.folder.join("packages");
    keyboard.host.layers.reload(&packages, &*keyboard.host.outside);
    keyboard.settle();
    assert_eq!(keyboard.on("N"), "below next", "it isn't tried again");

    keyboard.install_script("local.user.game", &game(), &breaks.replace("error(\"broke\")", ""));
    keyboard.host.layers.reload(&packages, &*keyboard.host.outside);
    keyboard.settle();
    assert_eq!((keyboard.stopped(), keyboard.on("N")), (None, "game label".into()));
}

#[test]
fn a_controller_turning_a_stopped_layer_off_and_on_doesnt_start_it() {
    let mut keyboard = Keyboard::new("controlled", "error('at once')");
    keyboard.doc["stacks"]["base"][0]["controlled"] = json!(true);
    keyboard.apply();
    for _ in 0..2 {
        keyboard.caps.lock().unwrap().set_controlled([GAME.to_owned()].into());
        keyboard.settle();
        assert_eq!((keyboard.stopped().is_some(), keyboard.on("F8")), (true, String::new()));
        keyboard.caps.lock().unwrap().set_controlled([].into());
        keyboard.settle();
    }
    assert_eq!(keyboard.log().iter().filter(|line| line.contains("Error")).count(), 1, "{:?}", keyboard.log());
}

#[test]
fn a_layer_whose_package_isnt_there_is_stopped_until_it_is() {
    let mut keyboard = Keyboard::empty("missing");
    keyboard.install_layer("local.user.game", &game(), r#"sublayers.binds:set_keys({ N = { id = "label" } })"#);
    let packages = keyboard.folder.join("packages");
    fs::remove_file(packages.join("layer.local.user.game.board")).unwrap();
    keyboard.apply();
    assert!(keyboard.stopped().is_some_and(|error| error.contains("isn't installed")));
    keyboard.install_script("local.user.game", &game(), r#"sublayers.binds:set_keys({ N = { id = "label" } })"#);
    keyboard.host.layers.reload(&packages, &*keyboard.host.outside);
    keyboard.settle();
    assert_eq!((keyboard.stopped(), keyboard.on("N")), (None, "game label".into()));
}

const SHOWS_ITS_MODE: &str = r#"
    bridge.on_mode(function(mode)
        print("heard", mode)
        sublayers.combat:set_active(mode == "combat")
    end)
"#;

#[test]
fn what_host_luau_sends_reaches_its_own_layers_script_and_no_other() {
    let mut keyboard = Keyboard::new("own-messages", SHOWS_ITS_MODE);
    let music = "layer.local.user.music";
    keyboard.install_layer("local.user.music", &game(), "bridge.on_mode(function(mode) print('music heard', mode) end)");
    keyboard.apply();
    keyboard.hear(keyboard.run_of(GAME), "combat");
    assert_eq!((keyboard.on("F9"), keyboard.printed()), ("media next".into(), vec!["heard\tcombat".to_owned()]));
    keyboard.hear(keyboard.run_of(music), "flight");
    assert_eq!((keyboard.on("F9"), keyboard.printed()), ("media next".into(), vec!["heard\tcombat".to_owned(), "music heard\tflight".into()]), "Game heard nothing of it");
}

#[test]
fn after_off_and_on_a_layer_shows_nothing_host_luau_sent_before() {
    let mut keyboard = Keyboard::new("sent-before", SHOWS_ITS_MODE);
    let before = keyboard.run_of(GAME);
    keyboard.hear(before, "combat");
    assert_eq!(keyboard.on("F9"), "media next");
    keyboard.turn(false);
    keyboard.turn(true);
    keyboard.hear(before, "combat");
    assert_eq!((keyboard.on("F9"), keyboard.printed().len()), (String::new(), 1), "it was on its way when the layer went off");
    assert_ne!(keyboard.run_of(GAME), before);
}

#[test]
fn a_failing_host_luau_turns_its_layer_off_until_the_layer_is_changed() {
    let mut keyboard = Keyboard::new("host-fails", r#"
        script.on_unload(function() print("bye") end)
        sublayers.binds:set_keys({ N = { id = "label" } })
    "#);
    let run = keyboard.run_of(GAME);
    let error = "running host.luau: runtime error: [string \"host.luau\"]:4: no answer\nstack traceback:\n\t[C]: in ?";
    keyboard.host.handle(Input::LayerFailed { run, error: error.into() });
    keyboard.settle();
    assert_eq!(keyboard.stopped().as_deref(), Some("host.luau:4: no answer"));
    assert_eq!((keyboard.on("N"), keyboard.on("F8"), keyboard.printed()), (String::new(), String::new(), vec!["bye".to_owned()]));
    assert!(!keyboard.log().iter().any(|line| line.contains("Error")), "the host has logged it");
    let packages = keyboard.folder.join("packages");
    keyboard.host.layers.reload(&packages, &*keyboard.host.outside);
    keyboard.settle();
    assert_eq!(keyboard.on("N"), "", "it isn't tried again");

    keyboard.install_script("local.user.game", &game(), r#"sublayers.binds:set_keys({ N = { id = "next" } })"#);
    keyboard.host.layers.reload(&packages, &*keyboard.host.outside);
    keyboard.settle();
    assert_eq!((keyboard.stopped(), keyboard.on("N")), (None, "game next".into()));
    keyboard.host.handle(Input::LayerFailed { run, error: error.into() });
    keyboard.settle();
    assert_eq!(keyboard.stopped(), None, "that was the run before");
}

#[test]
fn every_listed_move_is_allowed_and_no_other() {
    let state = |stage| match stage {
        Stage::Off => State::Off,
        Stage::Stopped => State::Stopped(Stopped::NotInstalled("gone".into())),
        Stage::Running => {
            let keyboard = Keyboard::empty("moves");
            keyboard.install_script("local.user.game", &game(), "");
            start(&LayerId(GAME.into()), 1, Variant::Ansi, &keyboard.folder.join("packages"), &*keyboard.host.outside)
        }
    };
    let stages = [Stage::Off, Stage::Running, Stage::Stopped];
    for (from, to) in stages.into_iter().flat_map(|from| stages.map(|to| (from, to))) {
        let (mut layer, next) = (state(from), state(to));
        let moved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| layer.change(|_| next))).is_ok();
        let listed = [(Stage::Off, Stage::Running), (Stage::Off, Stage::Stopped), (Stage::Running, Stage::Off), (Stage::Running, Stage::Stopped), (Stage::Stopped, Stage::Off)];
        assert_eq!(moved, listed.contains(&(from, to)), "{from:?} to {to:?}");
    }
}
