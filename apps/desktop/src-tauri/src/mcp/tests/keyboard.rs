//! What an AI reads about the setup the user last applied.

use glassdeck_api::{AppliedTheme, Theme};
use glassdeck_proto::{BUILT_IN_BACKGROUND, BUILT_IN_EFFECT};

use super::pictures::{MEDIA, add_pressable, apply, changed_sample, key_area, play_on};
use super::writing::with_ai;
use super::*;

/// Two clocks that look different, layers on both stacks, and a controller.
pub(super) fn full_room(name: &str) -> Room {
    let room = Room::new(name);
    add_sample(&room.library(), "widgets/clock");
    changed_sample(&room.library(), "effects/hue-clock", &[("config.luau", "option(\"linger\", \"Linger\", field.range(1, 0, 5))\n")]);
    changed_sample(&room.library(), "canvases/aurora", &[("config.luau", "option(\"speed\", \"Speed\", field.range(1, 0, 2))\n")]);
    add_pressable(&room.library());
    for (id, key) in [("music", "F7"), ("star-citizen", "F8"), ("typing", "F9")] {
        add_layer(&room.library(), id, &play_on(key, id));
    }
    apply(&room, json!({
        "format": 1,
        "background": aurora(),
        "effect": hue_clock(),
        "widgets": [clock(0, &json!({})), clock(700, &json!({ "seconds": true }))],
        "stacks": {
            "base": [{ "layer": "layer.local.user.typing" }, { "layer": "layer.local.user.music", "priority": "low" }, { "layer": "layer.local.user.star-citizen", "priority": "high", "controlled": true }],
            "fn": [{ "layer": "layer.local.user.music" }]
        }
    }));
    room
}

fn aurora() -> Value {
    json!({ "package": "background.local.user.aurora", "options": { "speed": 0.5 } })
}

fn aurora_on(runs_on: &str) -> Value {
    let mut aurora = aurora();
    aurora["runs_on"] = json!(runs_on);
    aurora
}

fn hue_clock() -> Value {
    json!({ "package": "effect.local.user.hue-clock", "options": { "linger": 3 } })
}

fn clock(x: u32, options: &Value) -> Value {
    json!({ "package": "widget.local.user.clock", "x": x, "y": 0, "w": 320, "h": 160, "options": options })
}

async fn keyboard(ai: &mut Ai) -> Value {
    ai.call("keyboard", json!({})).await.unwrap()
}

#[test]
fn an_ai_reads_the_applied_setup_without_a_picture() {
    let room = full_room("keyboard-setup");
    with_ai(&room, async |ai| {
        let answer = ai.ask("tools/call", json!({ "name": "keyboard", "arguments": {} })).await;
        let content = answer["result"]["content"].as_array().unwrap();
        assert_eq!((content.len(), &content[0]["type"]), (1, &json!("text")));
        assert_eq!(keyboard(ai).await, json!({
            "background": aurora_on("keyboard"),
            "effect": hue_clock(),
            "widgets": [clock(0, &json!({})), clock(700, &json!({ "seconds": true }))],
            "layers": [{ "id": "layer.local.user.star-citizen", "controlled": true }, { "id": "layer.local.user.typing", "controlled": false }, { "id": "layer.local.user.music", "controlled": false }],
            "fn_layers": [{ "id": "layer.local.user.music", "controlled": false }],
            "notes": []
        }));
    });
    let theme = Theme { stream: Some("monitor".into()), ..Theme::starting(BUILT_IN_BACKGROUND, BUILT_IN_EFFECT) };
    let mut theme = serde_json::to_value(theme).unwrap();
    theme["stacks"]["controller"] = json!("controller.local.user.my-keys");
    apply(&room, theme);
    with_ai(&room, async |ai| {
        assert_eq!(keyboard(ai).await, json!({
            "background": { "package": BUILT_IN_BACKGROUND, "options": {}, "runs_on": "keyboard" },
            "effect": { "package": BUILT_IN_EFFECT, "options": {} },
            "widgets": [],
            "layers": [],
            "fn_layers": [],
            "controller": "controller.local.user.my-keys",
            "notes": [
                "the live stream monitor covers the background while it's running",
                "the keyboard doesn't show controller.local.user.my-keys, because glassdeckd can't use the copy that was applied any more. The user has to apply one that works first",
                "controller.local.user.my-keys isn't in the library any more, so `read` can't give it"
            ]
        }));
    });
}

#[test]
fn an_ai_puts_the_applied_parts_in_a_picture_as_they_are() {
    let Some(native) = native_for_tests() else { return };
    let mut room = full_room("keyboard-to-picture");
    room.native = native;
    with_ai(&room, async |ai| {
        let mut asked = keyboard(ai).await;
        for part in [&asked["background"], &asked["effect"], &asked["widgets"][1]] {
            assert_ne!(part["options"], json!({}), "{part} has a chosen option, so losing it fails this test");
        }
        assert_eq!([&asked["background"]["options"], &asked["effect"]["options"], &asked["widgets"][1]["options"]], [&json!({ "speed": 0.5 }), &json!({ "linger": 3 }), &json!({ "seconds": true })]);
        asked.as_object_mut().unwrap().retain(|part, _| ["background", "effect", "widgets"].contains(&part.as_str()));
        asked["start_from"] = json!("empty");
        for runs_on in ["pc", "keyboard"] {
            asked["background"]["runs_on"] = json!(runs_on);
            let seen = key_area(ai, asked.clone()).await.unwrap();
            assert_eq!(seen.about["notes"], json!([]));
        }

        let seconds = room.library().join("widget.local.user.clock/config.luau");
        fs::write(seconds, "").unwrap();
        let seen = key_area(ai, asked.clone()).await.unwrap();
        assert_eq!(seen.about["notes"], json!(["widget.local.user.clock doesn't take the applied value of seconds any more, so seconds has its default"]));
        asked["widgets"][1]["options"]["seconds"] = json!(false);
        let refused = key_area(ai, asked).await.err().unwrap();
        assert!(refused.contains("there is no option seconds"), "it's neither the package's nor what was applied: {refused}");
    });
}

/// `keyboard` and `keyboard_picture` start from the same setup, so both have to say what of it isn't there.
#[test]
fn an_ai_is_told_what_the_keyboard_does_not_show() {
    let Some(native) = native_for_tests() else { return };
    let mut room = full_room("keyboard-not-shown");
    room.native = native;
    let whole = room.app.applied.lock().unwrap().clone().unwrap();
    let all_notes = |setup: &AppliedSetup| {
        *room.app.applied.lock().unwrap() = Some(setup.clone());
        let mut notes = Vec::new();
        with_ai(&room, async |ai| {
            notes = vec![keyboard(ai).await["notes"].clone(), key_area(ai, json!({})).await.unwrap().about["notes"].clone()];
        });
        notes
    };
    for id in ["background.local.user.aurora", "effect.local.user.hue-clock", "widget.local.user.clock", "layer.local.user.music", "layer.local.user.typing"] {
        let mut setup = whole.clone();
        setup.copies.packages.retain(|copy| copy.package != id);
        for notes in all_notes(&setup) {
            let says = format!("the keyboard doesn't show {id}, because glassdeckd can't use the copy that was applied any more. The user has to apply one that works first");
            assert_eq!(notes, json!([says]));
        }
    }
    let nothing = AppliedSetup { theme: whole.theme, copies: AppliedTheme::default(), problem: Some("its clock is damaged".to_owned()) };
    for notes in all_notes(&nothing) {
        assert_eq!(notes, json!(["the keyboard doesn't show this setup, because glassdeckd can't use what was applied any more: its clock is damaged. The user has to apply one that works first"]));
    }
    fs::write(room.library().join("layer.local.user.music/manifest.json"), "{").unwrap();
    with_ai(&room, async |ai| {
        let note = keyboard(ai).await["notes"][1].as_str().unwrap().to_owned();
        assert!(note.starts_with("layer.local.user.music can't be read in the library any more") && !note.contains("still"), "{note}");
    });
}

/// The description of `keyboard` says which parts go into a picture as they are.
#[test]
fn a_picture_takes_the_parts_that_keyboard_says_it_takes() {
    let Some(native) = native_for_tests() else { return };
    let mut room = full_room("keyboard-says");
    room.native = native;
    with_ai(&room, async |ai| {
        let applied = keyboard(ai).await;
        let mut taken = Vec::new();
        for (part, value) in applied.as_object().unwrap().iter().filter(|(part, _)| *part != "notes") {
            if key_area(ai, json!({ "start_from": "empty", part: value })).await.is_ok() {
                taken.push(part.clone());
            }
        }
        assert_eq!(taken, ["background", "effect", "widgets"]);
        let tools = ai.ask("tools/list", json!({})).await;
        let tool = tools["result"]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "keyboard").unwrap().clone();
        assert!(tool["description"].as_str().unwrap().contains("`keyboard_picture` takes the background, the effect and the widgets as they are here, and the layers by their ids"));
    });
}

#[test]
fn an_ai_reads_both_stacks_topmost_first_and_what_a_layer_puts_on_each_key() {
    let room = full_room("keyboard-layers");
    with_ai(&room, async |ai| {
        let applied = keyboard(ai).await;
        let ids = |stack: &str| applied[stack].as_array().unwrap().iter().map(|layer| layer["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!((ids("layers"), ids("fn_layers")), (vec!["layer.local.user.star-citizen".to_owned(), "layer.local.user.typing".into(), "layer.local.user.music".into()], vec!["layer.local.user.music".to_owned()]));
        let read = ai.call("read", json!({ "id": ids("layers")[0] })).await.unwrap();
        let layer: Value = serde_json::from_str(read["files"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(layer["details"]["sub_layers"][0]["slots"], json!({ "F8": { "set": MEDIA, "id": "play", "type": "action" } }));
    });
}

#[test]
fn an_ai_is_told_what_changed_or_was_deleted_since_it_was_applied() {
    let room = full_room("keyboard-changed");
    add_layer(&room.library(), "typing", &play_on("F10", "Typing"));
    fs::remove_dir_all(room.library().join("layer.local.user.music")).unwrap();
    fs::remove_dir_all(room.library().join(MEDIA)).unwrap();
    fs::write(room.library().join("widget.local.user.clock/keyboard.luau"), "script.on_draw(function() end)\n").unwrap();
    fs::write(room.library().join("effect.local.user.hue-clock/manifest.json"), "{").unwrap();
    with_ai(&room, async |ai| {
        let applied = keyboard(ai).await;
        assert_eq!(applied["layers"][2]["id"], "layer.local.user.music", "it's still on the keyboard");
        let notes: Vec<&str> = applied["notes"].as_array().unwrap().iter().map(|note| note.as_str().unwrap()).collect();
        let starts = [
            "effect.local.user.hue-clock can't be read in the library any more: ",
            "key_set.local.user.media isn't in the library any more, so `read` can't give it",
            "layer.local.user.music isn't in the library any more, so `read` can't give it",
            "layer.local.user.typing changed since it was applied, so the keyboard still shows it as it was",
            "widget.local.user.clock changed since it was applied",
        ];
        assert!(notes.len() == starts.len() && notes.iter().zip(starts).all(|(note, start)| note.starts_with(start)), "{notes:#?}");
    });
}

#[test]
fn an_ai_is_told_when_glassdeckd_is_not_running() {
    let room = Room::new("keyboard-no-glassdeckd");
    with_ai(&room, async |ai| {
        let refused = ai.call("keyboard", json!({})).await.unwrap_err();
        assert!(refused.contains("glassdeckd isn't running, so what the keyboard shows isn't known"), "{refused}");
    });
}

#[test]
fn an_ai_is_told_to_read_facts_as_text_and_keep_pictures_for_looks() {
    let room = Room::new("keyboard-guide");
    with_ai(&room, async |ai| {
        let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } });
        let guide = ai.ask("initialize", hello).await["result"]["instructions"].as_str().unwrap().to_owned();
        assert!(guide.contains("use `keyboard` and `read`, which are text; use a picture for how something looks"), "{guide}");
        let listed = ai.ask("tools/list", json!({})).await;
        let tools = listed["result"]["tools"].as_array().unwrap();
        let tool = |name: &str| tools.iter().find(|tool| tool["name"] == name).unwrap();
        for (name, says) in [("keyboard", "Use this for facts"), ("picture", "Use it to judge looks"), ("keyboard_picture", "`keyboard` gives the same setup as text")] {
            assert!(tool(name)["description"].as_str().unwrap().contains(says), "{name}");
            assert_eq!(tool(name)["annotations"]["readOnlyHint"], true);
        }
        assert_eq!(tool("keyboard")["annotations"]["openWorldHint"], false, "it runs no scripts");
    });
}
