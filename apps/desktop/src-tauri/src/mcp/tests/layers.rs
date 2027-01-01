//! What an AI learns of a layer's own scripts: which sub-layers they turn on, and what they put in them.

use super::pictures::{MEDIA, RED, add_pressable, differing, key_area, near, picture};
use super::running::{heard, internet, line, run, test_controller};
use super::writing::{with_ai, write};
use super::*;

const GAME: &str = "layer.local.user.game";
const CONFIG: &str = "action(\"label\", \"Label\", {}, function()\n    option(\"text\", \"Text\", field.text(\"\"))\nend)\n";
const BRIDGE: &str = "type Bind = { key: string, label: string }
export type binds = KeyboardState<{ Bind }>
export type state = KeyboardState<{ mode: string }>
";

/// Combat and flight follow the game, and the script lists the binds. `text = \"boom\"` fails while it draws.
const KEYBOARD: &str = "
print(\"started\")
bridge.on_state(function(state)
    sublayers.combat:set_active(state.mode == \"combat\")
    if state.mode == \"later\" then
        script.every(0.1, function() sublayers.combat:set_active(true) end)
    end
    if state.mode == \"broken\" then error(\"no such mode\") end
end)
bridge.on_binds(function(binds)
    local keys = {}
    for _, bind in binds do keys[bind.key] = { id = \"label\", options = { text = bind.label } } end
    sublayers.binds:set_keys(keys)
end)
script.actions.label.on_draw(function(key, ui)
    if key.options.text == \"boom\" then error(\"can't draw it\") end
    ui:rect({ offset = ui.size / 2, pivot = 0.5, size = ui.size, fill = color.hex(\"#ff0000\") })
end)
script.actions.label.on_pressed(function(key) print(key.id, key.options.text) end)
";

/// The layer in the project folder, with a key set beside it that the library lacks. Gives its folder.
fn add_game(room: &Room, keyboard: &str, host: &str) -> String {
    add_pressable(&room.project());
    let play = json!({ "set": MEDIA, "id": "play", "type": "action" });
    let sub_layers = json!([
        { "name": "combat", "type": "fixed", "on_by_default": false, "slots": { "F7": play } },
        { "name": "binds", "type": "dynamic", "on_by_default": true },
        { "name": "flight", "type": "fixed", "on_by_default": true, "slots": { "F8": play } }
    ]);
    add_layer(&room.project(), "game", &layer_with("Game", &json!({ MEDIA: { "options": {} } }), &sub_layers));
    let folder = room.project().join(GAME);
    for (file, text) in [("config.luau", CONFIG), ("bridge.luau", BRIDGE), ("keyboard.luau", keyboard), ("host.luau", host)] {
        write(&folder.join(file), text);
    }
    folder.to_str().unwrap().to_owned()
}

fn binds(on: &[(&str, &str)]) -> Value {
    let binds: Vec<Value> = on.iter().map(|(key, label)| json!({ "key": key, "label": label })).collect();
    json!({ "message": "binds", "value": binds })
}

fn state(mode: &str) -> Value {
    json!({ "message": "state", "value": { "mode": mode } })
}

fn label(text: &str) -> Value {
    json!({ "id": "label", "options": { "text": text } })
}

#[test]
fn an_ai_sees_which_sub_layers_are_on_and_what_the_script_put_in_the_dynamic_ones() {
    let room = Room::new("layer-messages");
    let game = add_game(&room, KEYBOARD, "");
    with_ai(&room, async |ai| {
        let mut combat = state("combat");
        combat["at"] = json!(0.2);
        let messages = json!([binds(&[("N", "Landing gear"), ("Numpad8", "Up")]), binds(&[("N", "Landing gear")]), combat, binds(&[])]);
        let tested = test_controller(ai, &game, json!({ "messages": messages })).await.unwrap();
        assert_eq!(tested, json!({
            "steps": [
                { "at": 0.0, "on": ["binds", "flight"] },
                { "at": 0.0, "message": "binds", "on": ["binds", "flight"], "filled": { "binds": { "N": label("Landing gear") } } },
                { "at": 0.0, "message": "binds", "on": ["binds", "flight"] },
                { "at": 0.2, "message": "state", "on": ["combat", "binds", "flight"] },
                { "at": 0.2, "message": "binds", "on": ["combat", "binds", "flight"], "filled": { "binds": {} } }
            ],
            "log": [line(GAME, "print", "started"), line(GAME, "print", "this keyboard has no Numpad8, so set_keys leaves it out")],
            "notes": []
        }));
        let later = test_controller(ai, &game, json!({ "messages": [state("later")], "seconds": 0.4 })).await.unwrap();
        let last = later["steps"].as_array().unwrap().last().unwrap();
        assert_eq!((&last["on"], &last["message"]), (&json!(["combat", "binds", "flight"]), &Value::Null), "a timer did it: {later:#}");
    });
}

#[test]
fn a_mistake_turns_a_tested_layer_off_as_on_the_keyboard() {
    let room = Room::new("layer-mistakes");
    let game = add_game(&room, KEYBOARD, "");
    with_ai(&room, async |ai| {
        for (message, says) in [(state("broken"), "keyboard.luau:8: no such mode"), (binds(&[("N", "boom")]), "can't draw it")] {
            let tested = test_controller(ai, &game, json!({ "messages": [message, state("combat")], "seconds": 0.1 })).await.unwrap();
            assert_eq!(tested["steps"].as_array().unwrap().last().unwrap()["on"], json!([]), "{tested:#}");
            assert!(heard(&tested, "error", says), "{tested:#}");
            assert_eq!(tested["log"].as_array().unwrap().iter().filter(|line| line["kind"] == "error").count(), 1, "{tested:#}");
        }
        write(&Path::new(&game).join("host.luau"), "script.every(0.05, function() error(\"no answer\") end)");
        let tested = test_controller(ai, &game, json!({ "host": true, "seconds": 0.3 })).await.unwrap();
        assert_eq!(tested["steps"].as_array().unwrap().last().unwrap()["on"], json!([]), "{tested:#}");
        assert!(heard(&tested, "error", "no answer"), "{tested:#}");
    });
}

#[test]
fn what_a_layer_does_not_take_is_refused() {
    let room = Room::new("layer-refused");
    let game = add_game(&room, KEYBOARD, "\n");
    let clock = add_sample(&room.library(), "widgets/clock");
    with_ai(&room, async |ai| {
        for (tool, asked, says) in [
            ("test_controller", json!({ "target": game, "layers": ["Music"] }), "Leave `layers` out"),
            ("test_controller", json!({ "target": game, "host": true }), "has no host.luau"),
            ("test_controller", json!({ "target": game, "messages": [{ "message": "mode", "value": "a" }] }), "It has binds, state"),
            ("picture", json!({ "target": game, "messages": [{ "message": "state", "value": { "mode": "a" }, "at": 1 }] }), "the run ends at 0.2"),
            ("picture", json!({ "target": game, "options": { "text": "a" } }), "no options of its own"),
            ("picture", json!({ "target": clock, "messages": [state("combat")] }), "only a layer can have `messages`"),
        ] {
            let refused = ai.call(tool, asked.clone()).await.unwrap_err();
            assert!(refused.contains(says), "{tool} with {asked} says {refused}");
        }
    });
}

#[test]
fn a_key_set_beside_a_layer_is_found_by_its_id_whatever_its_folder_is_called() {
    let room = Room::new("layer-beside");
    let game = add_game(&room, KEYBOARD, "");
    fs::rename(room.project().join(MEDIA), room.project().join("media")).unwrap();
    with_ai(&room, async |ai| {
        assert!(near(picture(ai, json!({ "target": game })).await.unwrap().on_key("F8"), RED));
        test_controller(ai, &game, json!({ "messages": [state("combat")] })).await.unwrap();
        run(ai, json!({ "target": game })).await.unwrap();
        let area = key_area(ai, json!({ "start_from": "empty", "folder": room.project(), "layers": [GAME] })).await.unwrap();
        assert!(near(area.on_key("F8"), RED));
    });
}

#[test]
fn an_empty_dynamic_sub_layer_that_is_emptied_did_not_change() {
    let room = Room::new("layer-emptied");
    let game = add_game(&room, &format!("{KEYBOARD}\nscript.every(0.05, function() sublayers.binds:set_keys({{}}) end)"), "");
    with_ai(&room, async |ai| {
        let tested = test_controller(ai, &game, json!({ "messages": [binds(&[])], "seconds": 0.2 })).await.unwrap();
        assert_eq!(tested["steps"], json!([{ "at": 0.0, "on": ["binds", "flight"] }, { "at": 0.0, "message": "binds", "on": ["binds", "flight"] }]));
    });
}

#[test]
fn an_ai_sees_a_layer_alone_after_the_messages_it_gives() {
    let room = Room::new("layer-picture");
    let game = add_game(&room, KEYBOARD, "keyboard.bridge.state({ mode = \"combat\" })");
    with_ai(&room, async |ai| {
        let sent = picture(ai, json!({ "target": game, "messages": [binds(&[("N", "Gear")])], "keys": [{ "key": "N" }] })).await.unwrap();
        assert_eq!(sent.size(), crate::images::PANEL);
        assert_eq!(["N", "F7", "F8"].map(|key| near(sent.on_key(key), RED)), [true, false, true], "the messages come in place of host.luau, which turns combat on");
        assert!(sent.logged(GAME, "print", "N\tGear"), "a key held from the start hears the key it got: {:#}", sent.about);
        let own = picture(ai, json!({ "target": game })).await.unwrap();
        assert_eq!(["N", "F7", "F8"].map(|key| near(own.on_key(key), RED)), [false, true, true], "without messages its host.luau runs");
    });
}

#[test]
fn the_whole_key_area_has_what_the_layers_scripts_did_and_a_failed_layer_is_off() {
    let room = Room::new("layer-area");
    add_game(&room, KEYBOARD, "keyboard.bridge.state({ mode = \"combat\" })\nkeyboard.bridge.binds({ { key = \"N\", label = \"Gear\" } })");
    let asked = json!({ "start_from": "empty", "folder": room.project(), "layers": [GAME] });
    with_ai(&room, async |ai| {
        let seen = key_area(ai, asked.clone()).await.unwrap();
        assert!(["N", "F7", "F8"].iter().all(|key| near(seen.on_key(key), RED)));
        write(&room.project().join(GAME).join("host.luau"), "error(\"no game\")");
        let failed = key_area(ai, asked).await.unwrap();
        assert!(failed.logged(GAME, "error", "no game"), "{:#}", failed.about);
        let plain = key_area(ai, json!({ "start_from": "empty" })).await.unwrap();
        assert_eq!(differing(&failed.picture, &plain.picture), 0);
    });
}

#[test]
fn an_ai_runs_a_layer_and_reads_what_both_scripts_printed() {
    let room = Room::new("layer-run");
    let (port, requests) = internet();
    let game = add_game(&room, KEYBOARD, &format!(
        "print(\"host\")\nscript.every(0.05, function()\n    local answer = net.get(\"http://127.0.0.1:{port}/\")\n    keyboard.bridge.binds({{ {{ key = \"N\", label = answer.error or answer.body }} }})\nend)\n"
    ));
    let asked = json!({ "target": game, "seconds": 0.5, "keys": [{ "key": "N", "down_at": 0.4 }] });
    with_ai(&room, async |ai| {
        let said = run(ai, asked.clone()).await.unwrap();
        assert!(heard(&said, "print", "started") && heard(&said, "print", "host") && heard(&said, "print", "N\tthe internet is off"), "{said:#}");
        assert!(requests.try_recv().is_err(), "a request went out");
        let mut online = asked;
        online["internet"] = json!(true);
        let said = run(ai, online).await.unwrap();
        assert!(heard(&said, "print", "N\tsunny"), "{said:#}");
    });
}

#[test]
fn the_guides_explain_sub_layers_and_a_layers_script_with_an_example_that_passes() {
    let guide = |name: &str| fs::read_to_string(Path::new(REPO).join("docs/guides").join(name)).unwrap();
    let layers = guide("layers.md");
    for told in ["fixed sub-layer", "dynamic one", "On by default", "set_active", "set_keys", "on_unload", "start from the top each time", "the layer turns off"] {
        assert!(layers.contains(told), "nothing on {told}");
    }
    assert!(guide("ai.md").contains("which sub-layers are on after each one"));
    let shown = layers.lines().filter_map(|line| line.strip_prefix("<!-- sample ")?.strip_suffix(" -->")).collect::<Vec<_>>();
    assert_eq!(shown.len(), 4);

    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("layer-guide", native);
    with_ai(&room, async |ai| {
        let example = ai.call("api_types", json!({ "kind": "layer" })).await.unwrap()["example"].clone();
        for file in example.as_array().unwrap() {
            write(&room.project().join(file["path"].as_str().unwrap()), file["text"].as_str().unwrap());
        }
        for path in shown {
            let (name, text) = (path.rsplit('/').next().unwrap(), fs::read_to_string(Path::new(REPO).join(path)).unwrap());
            assert!(example.as_array().unwrap().iter().any(|file| file["text"] == text), "the example has another {name}");
        }
        assert_eq!(ai.check(room.project().to_str().unwrap()).await["problems"], json!([]));
        let tested = test_controller(ai, room.project().join("layer.local.user.example").to_str().unwrap(), json!({ "messages": [{ "message": "mode", "value": "flight" }] })).await.unwrap();
        assert_eq!(tested["steps"].as_array().unwrap().last().unwrap()["on"], json!(["flight", "binds", "main"]));
    });
}
