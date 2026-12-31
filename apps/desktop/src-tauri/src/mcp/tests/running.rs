//! What an AI hears from the scripts it runs, and which layers a controller turns on.

use std::io::{Read, Write};
use std::net::TcpListener;

use super::keyboard::full_room;
use super::pictures::{add_image, changed_sample, play_on};
use super::writing::{with_ai, write};
use super::*;

async fn run(ai: &mut Ai, arguments: Value) -> Result<Value, String> {
    ai.call("run", arguments).await
}

fn line(from: &str, kind: &str, text: &str) -> Value {
    json!({ "from": from, "kind": kind, "text": text })
}

fn heard(answer: &Value, kind: &str, text: &str) -> bool {
    answer["log"].as_array().unwrap().iter().any(|line| line["kind"] == kind && line["text"].as_str().unwrap().contains(text))
}

/// A sample whose keyboard script also does `more`.
fn with_more(into: &Path, sample: &str, more: &str) -> String {
    let script = fs::read_to_string(Path::new(REPO).join("content").join(sample).join("keyboard.luau")).unwrap();
    changed_sample(into, sample, &[("keyboard.luau", &format!("{script}\n{more}\n"))])
}

#[test]
fn an_ai_reads_what_scripts_printed_without_a_picture() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("run-prints", native);
    let packages = ["widgets/clock", "effects/sparkle", "canvases/audio-spectrum", "key-sets/media"].map(|sample| with_more(&room.library(), sample, "print(\"hello\")"));
    with_ai(&room, async |ai| {
        for id in packages {
            let answer = ai.ask("tools/call", json!({ "name": "run", "arguments": { "target": id, "seconds": 0.1 } })).await;
            let content = answer["result"]["content"].as_array().unwrap();
            assert_eq!((content.len(), &content[0]["type"]), (1, &json!("text")), "{answer:#}");
            let said: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(said, json!({ "log": [line(&id, "print", "hello")], "notes": [] }));
        }
    });
}

#[test]
fn a_run_lasts_a_second_and_keeps_the_last_200_lines() {
    let room = Room::new("run-long");
    let chatty = with_more(&room.library(), "widgets/clock", "local n = 0\nscript.every(0.001, function() for _ = 1, 20 do n += 1 print(n) end end)");
    with_ai(&room, async |ai| {
        let started = std::time::Instant::now();
        let said = run(ai, json!({ "target": chatty })).await.unwrap();
        assert!(started.elapsed() >= Duration::from_secs(1));
        assert_eq!(said["log"].as_array().unwrap().len(), 200);
        assert!(said["notes"][0].as_str().unwrap().starts_with("the log is cut: "), "{:#}", said["notes"]);
        for seconds in [-0.1, 10.1] {
            assert!(run(ai, json!({ "target": chatty, "seconds": seconds })).await.unwrap_err().contains("0 to 10 seconds"));
        }
    });
}

#[test]
fn an_ai_reads_the_error_that_stopped_a_script_with_its_file_and_line() {
    let room = Room::new("run-error");
    let stopping = changed_sample(&room.library(), "widgets/clock", &[("keyboard.luau", "script.on_draw(function(_: Ui) print(\"start\") end)\nscript.every(0.05, function()\n    error(\"no more\")\nend)\n")]);
    write(&room.library().join(&stopping).join("host.luau"), "\nerror(\"no host\")\n");
    with_ai(&room, async |ai| {
        let said = run(ai, json!({ "target": stopping, "seconds": 0.3 })).await.unwrap();
        assert!(heard(&said, "error", "keyboard.luau\"]:3: no more"), "{said:#}");
        assert!(heard(&said, "error", "host.luau"), "{said:#}");
        assert!(said["log"].as_array().unwrap().iter().any(|line| line["text"].as_str().unwrap().contains(":2: no host")), "{said:#}");
    });
}

#[test]
fn an_ai_runs_a_package_in_its_project_folder_with_options_and_keys() {
    let room = Room::new("run-project");
    let widget = changed_sample(&room.project(), "widgets/clock", &[
        ("config.luau", "option(\"city\", \"City\", field.text(\"London\"))\n"),
        ("keyboard.luau", "script.on_options(function(options) print(options.city) end)\nscript.on_draw(function(ui: Ui) print(`{ui.size.x} x {ui.size.y}`) end)\n"),
    ]);
    let keys = with_more(&room.project(), "key-sets/media", "script.actions.play.on_pressed(function() print(\"down\") end)\nscript.actions.play.on_released(function() print(\"up\") end)");
    with_ai(&room, async |ai| {
        let said = run(ai, json!({ "target": room.project().join(&widget), "options": { "city": "Lagos" }, "width": 320, "height": 160, "seconds": 0.1 })).await.unwrap();
        assert_eq!(said["log"], json!([line(&widget, "print", "Lagos"), line(&widget, "print", "320 x 160")]));
        let said = run(ai, json!({ "target": room.project().join(&keys), "keys": [{ "key": "play", "up_at": 0.1 }], "seconds": 0.2 })).await.unwrap();
        assert_eq!(said["log"], json!([line(&keys, "print", "down"), line(&keys, "print", "up")]));
        assert!(run(ai, json!({ "target": keys })).await.unwrap_err().contains("the library has no"));
    });
}

/// Answers every request with "sunny", and gives the first line of each one it got.
fn internet() -> (u16, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (heard, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().map(Result::unwrap) {
            let mut request = [0; 4096];
            let read = stream.read(&mut request).unwrap();
            let first = String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or_default().to_owned();
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nsunny");
            if heard.send(first).is_err() {
                return;
            }
        }
    });
    (port, requests)
}

#[test]
fn scripts_reach_the_internet_only_when_the_ai_asks() {
    let room = Room::new("run-internet");
    let (port, requests) = internet();
    let online = add_sample(&room.library(), "widgets/clock");
    let script = format!(
        "script.every(0.05, function()\n    local answer = net.get(\"http://127.0.0.1:{port}/weather\")\n    print(answer.error or answer.body)\nend)\n\
         net.websocket(\"ws://127.0.0.1:{port}/live\").on_close(function(_, reason) print(`closed: {{reason}}`) end)\n"
    );
    write(&room.library().join(&online).join("host.luau"), script);
    with_ai(&room, async |ai| {
        let said = run(ai, json!({ "target": online, "seconds": 0.3 })).await.unwrap();
        assert!(heard(&said, "print", "closed: the internet is off"), "{said:#}");
        assert!(said["log"].as_array().unwrap().iter().any(|line| line["text"] == "the internet is off"), "{said:#}");
        assert!(requests.try_recv().is_err(), "a request went out");

        let said = run(ai, json!({ "target": online, "seconds": 1, "internet": true })).await.unwrap();
        assert!(said["log"].as_array().unwrap().iter().any(|line| line["text"] == "sunny"), "{said:#}");
        assert!(!heard(&said, "print", "the internet is off"), "{said:#}");
        let reached: std::collections::BTreeSet<String> = requests.try_iter().collect();
        assert_eq!(reached, ["GET /live HTTP/1.1", "GET /weather HTTP/1.1"].map(str::to_owned).into());
    });
}

#[test]
fn an_ai_is_told_what_to_use_when_there_is_nothing_to_run() {
    let room = Room::new("run-nothing");
    let photo = add_image(&room.library(), "photo", [200, 40, 90]);
    let controller = add_controller(&room, "", "");
    let clock = add_sample(&room.library(), "widgets/clock");
    add_layer(&room.library(), "music", &empty_layer("Music"));
    with_ai(&room, async |ai| {
        for (tool, target, said) in [
            ("run", photo.as_str(), "it has no scripts to run. `picture` shows it"),
            ("run", &controller, "`test_controller` runs one"),
            ("picture", &controller, "`test_controller` runs one"),
            ("run", "layer.local.user.music", "`keyboard_picture` shows it with its key sets"),
            ("test_controller", &clock, "isn't a controller. `run` runs the scripts"),
        ] {
            let refused = ai.call(tool, json!({ "target": target })).await.unwrap_err();
            assert!(refused.contains(said), "{tool} on {target} says {refused}");
        }
    });
}

const BRIDGE: &str = "type Track = { title: string, tint: Color?, at: vector }
export type focus = KeyboardState<string?>
export type track = KeyboardEvent<Track>
";

/// Music follows the app in front, and Game comes on a moment after.
const KEYBOARD: &str = "
print(\"started\")
bridge.on_focus(function(app: string?)
    layers.controlled.Music:set_active(app == \"Spotify\")
    if app == \"Game\" then
        script.every(0.1, function() layers.controlled.Game:set_active(true) end)
    end
    if app == \"Broken\" then error(\"no such app\") end
end)
bridge.on_track(function(track) print(track.title, track.tint, track.at) end)
";

/// A controller in the project folder, whose `host.luau` is `host`. Gives its folder.
pub(super) fn add_controller(room: &Room, keyboard: &str, host: &str) -> String {
    let id = "controller.local.user.games";
    let folder = room.project().join(id);
    let manifest = json!({ "format": 1, "api": glassdeck_package::API, "id": "local.user.games", "title": "Games", "version": "1.0.0", "type": "controller", "details": { "format": 1 } });
    write(&folder.join("manifest.json"), manifest.to_string());
    write(&folder.join("keyboard.luau"), keyboard);
    write(&folder.join("bridge.luau"), BRIDGE);
    if !host.is_empty() {
        write(&folder.join("host.luau"), host);
    }
    folder.to_str().unwrap().to_owned()
}

async fn test_controller(ai: &mut Ai, target: &str, mut arguments: Value) -> Result<Value, String> {
    arguments["target"] = json!(target);
    ai.call("test_controller", arguments).await
}

#[test]
fn an_ai_sees_which_layers_are_on_at_the_start_and_after_each_message() {
    let room = Room::new("controller-messages");
    let controller = add_controller(&room, KEYBOARD, "");
    with_ai(&room, async |ai| {
        let messages = json!([
            { "message": "focus", "value": "Spotify" },
            { "message": "track", "value": { "title": "Hey", "tint": "#ff0000", "at": [1, 2, 3] } },
            { "message": "focus", "value": null, "at": 0.2 }
        ]);
        let tested = test_controller(ai, &controller, json!({ "layers": ["Music", "Game"], "messages": messages })).await.unwrap();
        assert_eq!(tested["steps"], json!([
            { "at": 0.0, "on": [] },
            { "at": 0.0, "message": "focus", "on": ["Music"] },
            { "at": 0.0, "message": "track", "on": ["Music"] },
            { "at": 0.2, "message": "focus", "on": [] }
        ]));
        assert!(heard(&tested, "print", "started") && heard(&tested, "print", "Hey"), "{tested:#}");
        assert_eq!(tested["notes"], json!([]));
    });
}

#[test]
fn an_ai_sees_when_a_timer_turned_a_layer_on() {
    let room = Room::new("controller-timer");
    let controller = add_controller(&room, KEYBOARD, "");
    with_ai(&room, async |ai| {
        let asked = json!({ "layers": ["Music", "Game"], "messages": [{ "message": "focus", "value": "Game", "at": 0.1 }], "seconds": 0.6 });
        let tested = test_controller(ai, &controller, asked).await.unwrap();
        let steps = tested["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3, "{steps:#?}");
        assert_eq!((&steps[2]["on"], &steps[2]["message"]), (&json!(["Game"]), &Value::Null));
        assert!((0.2..0.5).contains(&steps[2]["at"].as_f64().unwrap()), "{steps:#?}");
    });
}

#[test]
fn a_message_that_the_controller_does_not_take_is_refused() {
    let room = Room::new("controller-refused");
    let controller = add_controller(&room, KEYBOARD, "");
    with_ai(&room, async |ai| {
        let track = |title: Value| json!({ "message": "track", "value": { "title": title, "at": [0, 0] } });
        for (asked, said) in [
            (json!({ "messages": [{ "message": "app", "value": "Code" }] }), "bridge.luau has no message app. It has focus, track"),
            (json!({ "messages": [{ "message": "focus", "value": 3 }] }), "focus takes text, not 3"),
            (json!({ "messages": [track(json!(true))] }), "track.title takes text, not true"),
            (json!({ "messages": [{ "message": "focus", "value": null, "at": 1 }, { "message": "focus", "value": null, "at": 0.5 }] }), "before the message in front of it"),
            (json!({ "messages": [{ "message": "focus", "value": null, "at": 1 }], "seconds": 0.5 }), "the test ends at 0.5"),
            (json!({ "seconds": 11 }), "0 to 10 seconds"),
            (json!({ "internet": true }), "ask for `host` too"),
            (json!({ "host": true }), "has no host.luau"),
        ] {
            let mut asked = asked;
            asked["layers"] = json!(["Music", "Game"]);
            let refused = test_controller(ai, &controller, asked.clone()).await.unwrap_err();
            assert!(refused.contains(said), "{asked} says {refused}");
        }
    });
}

#[test]
fn a_controller_that_stops_has_no_layers_on() {
    let room = Room::new("controller-stops");
    let controller = add_controller(&room, KEYBOARD, "");
    with_ai(&room, async |ai| {
        let messages = json!([{ "message": "focus", "value": "Spotify" }, { "message": "focus", "value": "Broken" }, { "message": "focus", "value": "Spotify" }]);
        let tested = test_controller(ai, &controller, json!({ "layers": ["Music", "Game"], "messages": messages })).await.unwrap();
        let on: Vec<&Value> = tested["steps"].as_array().unwrap().iter().map(|step| &step["on"]).collect();
        assert_eq!(on, [&json!([]), &json!(["Music"]), &json!([]), &json!([])]);
        let errors: Vec<&Value> = tested["log"].as_array().unwrap().iter().filter(|line| line["kind"] == "error").collect();
        assert_eq!(errors.len(), 1, "{tested:#}");
        assert!(errors[0]["text"].as_str().unwrap().contains(":8: no such app"), "{errors:?}");
    });
}

#[test]
fn an_ai_tests_a_controller_with_its_own_host_script() {
    let room = Room::new("controller-host");
    let (port, requests) = internet();
    let host = format!(
        "keyboard.bridge.focus(\"Spotify\")\nprint(\"app\", type(system.focused_app()))\n\
         script.every(0.1, function()\n    local answer = net.get(\"http://127.0.0.1:{port}/\")\n    keyboard.bridge.track({{ title = answer.error or answer.body, at = vector.create(0, 0, 0) }})\nend)\n"
    );
    let controller = add_controller(&room, KEYBOARD, &host);
    with_ai(&room, async |ai| {
        let mut asked = json!({ "layers": ["Music", "Game"], "host": true, "seconds": 0.5 });
        let tested = test_controller(ai, &controller, asked.clone()).await.unwrap();
        let focus = tested["steps"].as_array().unwrap().iter().find(|step| step["message"] == "focus").unwrap();
        assert_eq!(focus["on"], json!(["Music"]));
        assert!(heard(&tested, "print", "the internet is off"), "{tested:#}");
        assert!(requests.try_recv().is_err(), "a request went out");
        asked["internet"] = json!(true);
        asked["seconds"] = json!(1);
        let tested = test_controller(ai, &controller, asked).await.unwrap();
        assert!(heard(&tested, "print", "sunny"), "{tested:#}");
    });
}

#[test]
fn a_controller_test_uses_the_applied_controlled_layers() {
    let room = full_room("controller-applied");
    let controller = add_controller(&room, "layers.controlled[\"star-citizen\"]:set_active(true)", "");
    with_ai(&room, async |ai| {
        let tested = test_controller(ai, &controller, json!({})).await.unwrap();
        assert_eq!((&tested["steps"], &tested["notes"]), (&json!([{ "at": 0.0, "on": ["star-citizen"] }]), &json!([])));
        add_layer(&room.library(), "star-citizen", &play_on("F8", "Ship"));
        let tested = test_controller(ai, &controller, json!({})).await.unwrap();
        assert_eq!(tested["notes"], json!(["layer.local.user.star-citizen changed since it was applied, so the keyboard still shows it as it was"]));
        assert!(heard(&tested, "error", "it has Ship"), "{tested:#}");
        *room.app.applied.lock().unwrap() = None;
        let refused = test_controller(ai, &controller, json!({})).await.unwrap_err();
        assert!(refused.contains("Give them in `layers`") && refused.contains("glassdeckd isn't running"), "{refused}");
    });
}

#[test]
fn every_tool_says_the_same_of_a_layer_whose_applied_copy_is_missing_or_older() {
    let room = full_room("controller-copies");
    let controller = add_controller(&room, "print(\"started\")", "");
    let whole = room.app.applied.lock().unwrap().clone().unwrap();
    let copy_of = |setup: &AppliedSetup| setup.copies.packages.iter().position(|copy| copy.package == "layer.local.user.star-citizen").unwrap();
    let (mut older, mut missing) = (whole.clone(), whole.clone());
    older.copies.packages[copy_of(&whole)].content_hash = "another".into();
    missing.copies.packages.remove(copy_of(&whole));
    with_ai(&room, async |ai| {
        for (setup, says) in [(whole, None), (older, Some("changed since it was applied")), (missing, Some("the keyboard doesn't show layer.local.user.star-citizen"))] {
            *room.app.applied.lock().unwrap() = Some(setup);
            let tested = test_controller(ai, &controller, json!({})).await.unwrap()["notes"].clone();
            assert_eq!(tested, ai.call("keyboard", json!({})).await.unwrap()["notes"]);
            assert_eq!(tested.as_array().unwrap().len(), usize::from(says.is_some()), "{tested:#}");
            assert!(says.is_none_or(|says| tested[0].as_str().unwrap().contains(says)), "{tested:#}");
        }
    });
}

#[test]
fn a_test_message_can_be_as_large_as_one_from_host_luau_and_no_larger() {
    let room = Room::new("controller-size");
    with_ai(&room, async |ai| {
        for length in [10, 61_000, 61_430, 61_440, 62_000, 70_000] {
            let sends = add_controller(&room, "bridge.on_focus(function(_: string?) print(\"heard\") end)", &format!("keyboard.bridge.focus(string.rep(\"x\", {length}))"));
            let from_host = test_controller(ai, &sends, json!({ "layers": [], "host": true, "seconds": 0.2 })).await.unwrap();
            let from_test = test_controller(ai, &sends, json!({ "layers": [], "messages": [{ "message": "focus", "value": "x".repeat(length) }] })).await;
            assert_eq!(from_test.is_ok(), heard(&from_host, "print", "heard"), "{length}: {from_host:#}");
            if let Err(why) = from_test {
                assert!(heard(&from_host, "error", &why), "{why}\n{from_host:#}");
            }
        }
    });
}

#[test]
fn the_guide_explains_running_scripts_and_testing_controllers() {
    let guide = fs::read_to_string(Path::new(REPO).join("docs/guides/ai.md")).unwrap();
    let start = guide.find("## Finding out what a script does").unwrap();
    let section = guide[start..].split("\n## ").next().unwrap();
    for told in ["`run` runs", "`test_controller` runs", "internet is off", "`host.luau`", "never get your secrets"] {
        assert!(section.contains(told), "nothing on {told}");
    }
}
