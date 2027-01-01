//! An AI asks the user to apply something. The user's side is played by a thread that presses the dialog's
//! buttons.

use std::thread;

use glassdeck_api::KeyboardLink;

use super::pictures::{add_image, add_pressable, apply, changed_sample, play_on};
use super::running::add_controller;
use super::writing::with_ai;
use super::*;
use crate::apply_request::{ApplyFailure, Pressed, Stage};
use crate::check::Folders;

const CLOCK: &str = "widget.local.user.clock";
const CONTROLLER: &str = "controller.local.user.games";

/// A room where the user applied a photo, the clock and three layers. The library has more.
fn asking_room(name: &str) -> Room {
    let room = Room::new(name);
    let library = room.library();
    add_image(&library, "photo", [200, 0, 0]);
    add_image(&library, "other", [0, 200, 0]);
    add_sample(&library, "widgets/clock");
    add_sample(&library, "widgets/weather");
    add_sample(&library, "effects/ripple");
    add_pressable(&library);
    copy(Path::new(&add_controller(&room, "", "")), &library.join(CONTROLLER));
    add_layer(&library, "music", &play_on("F7", "Music"));
    for (id, name) in [("shortcuts", "Shortcuts"), ("desk", "Desk"), ("star-citizen", "Star Citizen")] {
        add_layer(&library, id, &empty_layer(name));
    }
    *room.app.link.lock().unwrap() = Some(KeyboardLink::Connected);
    apply(&room, json!({
        "format": 1,
        "background": { "package": "background.local.user.photo" },
        "stream": "desk",
        "widgets": [{ "package": CLOCK, "x": 0, "y": 0, "w": 320, "h": 160 }],
        "stacks": { "base": [{ "layer": "layer.local.user.shortcuts", "priority": "high" }, { "layer": "layer.local.user.music" }, { "layer": "layer.local.user.desk" }] }
    }));
    room
}

/// Presses the buttons in the next question the user is shown, once it's there.
fn user_presses(room: &Room, presses: Vec<Pressed>) -> thread::JoinHandle<ApplyQuestion> {
    let app = room.app.clone();
    let before = app.shown.lock().unwrap().len();
    thread::spawn(move || {
        let asked = loop {
            if let Some(asked) = app.shown.lock().unwrap().get(before) {
                break asked.clone();
            }
            thread::sleep(Duration::from_millis(5));
        };
        for pressed in presses {
            app.question.press(asked.id, pressed).unwrap();
        }
        asked
    })
}

/// What the user is shown for `asked`, and what the AI is told once the user says no.
async fn shown_for(room: &Room, ai: &mut Ai, asked: Value) -> Value {
    let user = user_presses(room, vec![Pressed::Close]);
    let told = ai.call("ask_to_apply", asked).await.unwrap();
    assert_eq!(told["answer"], "no", "{told:#}");
    serde_json::to_value(user.join().unwrap().change).unwrap()
}

fn section(part: &str, rows: &[Value]) -> Value {
    json!({ "part": part, "rows": rows })
}

fn row(name: &str, differences: &[&str]) -> Value {
    json!({ "name": name, "controlled": false, "differences": differences })
}

fn controlled(name: &str, differences: &[&str]) -> Value {
    json!({ "name": name, "controlled": true, "differences": differences })
}

#[test]
fn the_user_sees_which_layers_an_ai_adds_moves_removes_and_makes_controlled() {
    let room = asking_room("asking-layers");
    with_ai(&room, async |ai| {
        let change = shown_for(&room, ai, json!({
            "layers": [{ "id": "layer.local.user.star-citizen", "controlled": true }, { "id": "layer.local.user.desk", "controlled": false }, { "id": "layer.local.user.music", "controlled": true }],
            "fn_layers": [{ "id": "layer.local.user.desk", "controlled": false }],
            "controller": CONTROLLER
        })).await;
        assert_eq!(change["sections"], json!([
            section("key_layers", &[controlled("Star Citizen", &["added"]), row("Desk", &["moved"]), controlled("Music", &["now_controlled"]), row("Shortcuts", &["removed"])]),
            section("fn_layers", &[row("Desk", &["added"])]),
            section("controller", &[row("Games", &["added"])]),
        ]));
        assert_eq!(change["parts"], json!(["key_layers", "fn_layers", "controller"]));
        assert_eq!(change["wanted"]["stream"], "desk", "the stream stays");

        let raised = shown_for(&room, ai, json!({ "layers": [{ "id": "layer.local.user.desk", "controlled": false }, { "id": "layer.local.user.shortcuts", "controlled": false }, { "id": "layer.local.user.music", "controlled": false }] })).await;
        let priorities: Vec<&Value> = raised["wanted"]["stacks"]["base"].as_array().unwrap().iter().map(|entry| &entry["priority"]).collect();
        assert_eq!(priorities, ["high", "high", "normal"], "Desk gets the priority of the one it's put above");
        assert_eq!(raised["sections"], json!([section("key_layers", &[row("Desk", &["moved"])])]));
    });
}

#[test]
fn an_ai_asks_for_a_background_an_effect_and_widgets_as_keyboard_gives_them() {
    let room = asking_room("asking-parts");
    with_ai(&room, async |ai| {
        let mut now = ai.call("keyboard", json!({})).await.unwrap();
        now.as_object_mut().unwrap().remove("notes");
        let same = ai.call("ask_to_apply", now.clone()).await.unwrap();
        assert_eq!(same["answer"], "nothing_to_change", "{same:#}");
        assert!(room.app.shown.lock().unwrap().is_empty());

        now["background"] = json!({ "package": "background.local.user.other" });
        now["effect"] = json!({ "package": "effect.local.user.ripple" });
        now["widgets"][0]["x"] = json!(400);
        now["widgets"].as_array_mut().unwrap().push(json!({ "package": "widget.local.user.weather", "x": 0, "y": 0, "w": 320, "h": 160 }));
        let user = user_presses(&room, vec![Pressed::Close]);
        let told = ai.call("ask_to_apply", now).await.unwrap();
        let change = serde_json::to_value(user.join().unwrap().change).unwrap();
        assert_eq!(change["sections"], json!([
            section("background", &[row("other", &["added"]), row("photo", &["removed"])]),
            section("key_effect", &[row("Ripple", &["added"])]),
            section("widgets", &[row("Clock", &["moved"]), row("Weather", &["added"])]),
        ]));
        assert_eq!(told["notes"], json!(["the live stream desk still covers the background while it's running"]));
    });
}

#[test]
fn an_ai_asks_to_apply_the_new_versions_of_what_is_on_the_keyboard() {
    let room = asking_room("asking-newer");
    with_ai(&room, async |ai| {
        changed_sample(&room.library(), "widgets/clock", &[("keyboard.luau", "-- a new one\n")]);
        add_layer(&room.library(), "music", &play_on("F8", "Music"));
        changed_sample(&room.library(), "widgets/weather", &[("keyboard.luau", "-- not on the keyboard\n")]);
        let change = shown_for(&room, ai, json!({})).await;
        assert_eq!(change["sections"], json!([
            section("key_layers", &[row("Music", &["new_version"])]),
            section("widgets", &[row("Clock", &["new_version"])]),
        ]));
        assert_eq!(change["parts"], json!([]), "the user's own changes to a part stay when only its version is new");
    });
}

#[test]
fn what_cant_be_applied_is_refused_and_the_user_isnt_asked() {
    let room = asking_room("asking-refused");
    add_layer(&room.library(), "broken", &layer("Broken", &json!({ "key_set.local.user.gone": {} }), &json!({ "F7": { "set": "key_set.local.user.gone", "id": "play", "type": "action" } })));
    let at = |package: &str, x: u32| json!({ "package": package, "x": x, "y": 0, "w": 320, "h": 160 });
    with_ai(&room, async |ai| {
        let refused = [
            (json!({ "widgets": [at(CLOCK, 0), at("widget.local.user.weather", 100)] }), "overlap"),
            (json!({ "widgets": [at(CLOCK, 1800)] }), "outside the key area"),
            (json!({ "widgets": [at("widget.local.user.tides", 0)] }), "the library has no"),
            (json!({ "layers": [{ "id": "layer.local.user.broken", "controlled": false }] }), "key_set.local.user.gone"),
            (json!({ "layers": [{ "id": "layer.local.user.music", "controlled": false }, { "id": "layer.local.user.music", "controlled": true }] }), "twice"),
            (json!({ "controller": CLOCK }), "isn't the id of a controller"),
            (json!({ "effect": { "package": "effect.local.user.ripple", "options": { "wings": 2 } } }), "wings"),
            (json!({ "background": { "package": "background.local.user.other", "runs_on": "pc" } }), "Only a canvas"),
            (json!({ "background": { "package": glassdeck_proto::BUILT_IN_BACKGROUND, "runs_on": "pc" } }), "Only a canvas"),
        ];
        for (asked, why) in refused {
            let told = ai.call("ask_to_apply", asked.clone()).await.unwrap_err();
            assert!(told.contains(why), "{asked}: {told}");
        }
        *room.app.keyboard_problem.lock().unwrap() = Some("the keyboard is being updated");
        assert_eq!(ai.call("ask_to_apply", json!({ "layers": [] })).await.unwrap_err(), "the keyboard is being updated");
    });
    assert!(room.app.shown.lock().unwrap().is_empty());
}

#[test]
fn a_package_that_doesnt_build_is_refused_and_the_user_isnt_asked() {
    let Some(native) = native_for_tests() else { return };
    let mut room = asking_room("asking-unbuildable");
    room.app.builds_in = Some(BuildsIn { library: room.library(), outbox: room.folder.join("outbox"), native });
    room.app.question = Arc::new(OpenQuestion::waiting_for(Duration::from_millis(100)));
    let library = room.library();
    fs::write(library.join("background.local.user.photo").join(crate::images::IMAGE_RECORD), "{}").unwrap();
    let broken = [
        ("background", changed_sample(&library, "canvases/plasma-grid", &[("canvas.slang", "not a shader")])),
        ("effect", changed_sample(&library, "effects/ripple", &[("effect.slang", "not a shader")])),
        ("widgets", changed_sample(&library, "widgets/pomodoro", &[("keyboard.luau", "end")])),
    ];
    with_ai(&room, async |ai| {
        for (part, id) in broken {
            let asked = if part == "widgets" { json!([{ "package": id, "x": 0, "y": 0, "w": 320, "h": 160 }]) } else { json!({ "package": id }) };
            let told = ai.call("ask_to_apply", json!({ part: asked })).await.map(|answer| answer["answer"].clone());
            assert!(told.as_ref().is_err_and(|why| why.contains(&id)), "{id}: {told:?}");
        }
    });
    assert!(room.app.shown.lock().unwrap().is_empty());
}

#[test]
fn the_keyboard_has_all_of_it_only_when_the_overview_has_nothing_to_apply() {
    let mut room = asking_room("asking-in-step");
    room.app.question = Arc::new(OpenQuestion::waiting_for(Duration::from_millis(20)));
    let applied = room.app.applied.lock().unwrap().clone().unwrap();
    let clock = applied.copies.packages.iter().position(|copy| copy.package == CLOCK).unwrap();
    let copies = [(None, false), (Some(true), false), (Some(false), false), (None, true), (Some(true), true)];
    with_ai(&room, async |ai| {
        for (on_keyboard, older) in copies {
            let mut now = applied.clone();
            let copy = &mut now.copies.packages[clock];
            copy.on_keyboard = on_keyboard;
            if older {
                copy.content_hash = "another".into();
            }
            *room.app.applied.lock().unwrap() = Some(now);
            let told = ai.call("ask_to_apply", json!({})).await.unwrap();
            let needs_applying = older || on_keyboard == Some(false);
            assert_eq!(told["answer"] != "nothing_to_change", needs_applying, "{on_keyboard:?}, {older}: {told:#}");
            if let Some(shown) = room.app.question.shown() {
                room.app.question.press(shown.id, Pressed::Close).unwrap();
                ai.call("ask_to_apply", json!({})).await.unwrap();
            }
        }
    });
}

/// As the app's command does when the user presses a button: whether to go on, and what the dialog shows then.
fn press(room: &Room, id: u32, pressed: Pressed) -> (bool, Option<Stage>) {
    let folders = || Ok(Folders { library: room.library(), native: PathBuf::new(), scratch: room.folder.join("pressing") });
    let answer = crate::apply_request::press(id, pressed, folders, &room.app);
    (answer.taken, answer.open.map(|question| question.stage))
}

#[test]
fn only_what_the_dialog_lists_is_applied() {
    let mut room = asking_room("asking-stale");
    room.app.question = Arc::new(OpenQuestion::waiting_for(Duration::from_millis(100)));
    let library = room.library();
    with_ai(&room, async |ai| {
        assert_eq!(ai.call("ask_to_apply", json!({ "layers": [] })).await.unwrap()["answer"], "not_yet");
        let listed = || serde_json::to_value(room.app.question.shown().unwrap().change.sections).unwrap().to_string();
        assert!(!listed().contains("Clock"));
        for (version, again) in [("1", false), ("2", true)] {
            let shown = room.app.question.shown().unwrap();
            changed_sample(&library, "widgets/clock", &[("keyboard.luau", &format!("local version = {version}\n"))]);
            if again {
                assert_eq!(ai.call("ask_to_apply", json!({ "layers": [] })).await.unwrap()["answer"], "not_yet");
            }
            assert_eq!(press(&room, shown.id, Pressed::Apply), (false, Some(Stage::Asking { changed: true })), "it listed another version than would be applied");
            assert!(listed().contains("Clock"), "{}", listed());
        }
        let id = room.app.question.shown().unwrap().id;
        fs::remove_dir_all(library.join("widget.local.user.clock")).unwrap();
        assert!(matches!(press(&room, id, Pressed::Apply), (false, Some(Stage::Failed { why: ApplyFailure::CantApplyNow { why } })) if why.contains(CLOCK)));
        add_sample(&library, "widgets/clock");
        assert_eq!(press(&room, id, Pressed::Apply), (false, Some(Stage::Asking { changed: true })));
        let id = room.app.question.shown().unwrap().id;
        assert_eq!(press(&room, id, Pressed::Apply), (true, Some(Stage::Applying)));
        assert_eq!(press(&room, id, Pressed::Apply), (false, Some(Stage::Applying)), "a second click applies nothing");
        assert_eq!(press(&room, id, Pressed::Applied), (true, None));
    });
}

#[test]
fn a_keyboard_that_isnt_set_up_or_is_being_updated_cant_be_asked_for() {
    use crate::keyboard::{Computer, Keyboard, KeyboardError, Scanner};
    let flux = Keyboard::Flux { scanner: Scanner::Missing, computer: Computer { bridge: String::new(), display: String::new(), free_bytes: 0 } };
    assert!(crate::mcp::why_not_apply(&Ok(flux)).unwrap().contains("isn't set up"));
    for busy in [KeyboardError::Busy, KeyboardError::InUse] {
        assert!(crate::mcp::why_not_apply(&Err(busy)).unwrap().contains("being updated"));
    }
    assert_eq!(crate::mcp::why_not_apply(&Ok(Keyboard::Absent)), None);
    assert_eq!(crate::mcp::why_not_apply(&Err(KeyboardError::Failed)), None);
}

#[test]
fn an_ai_is_told_what_the_user_answered() {
    let room = asking_room("asking-answers");
    let failed = || Pressed::ApplyFailed { why: ApplyFailure::Refused { shown: "The keyboard isn't connected".into() } };
    let answers = [
        (vec![Pressed::Apply, Pressed::Applied], "applied", "it's on the keyboard"),
        (vec![Pressed::Close], "no", "Nothing changed"),
        (vec![Pressed::ShowInOverview], "shown_in_overview", "It isn't applied yet"),
        (vec![Pressed::Apply, failed(), Pressed::Close], "failed", "The keyboard isn't connected"),
        (vec![Pressed::Apply, failed(), Pressed::Apply, Pressed::Applied], "applied", "it's on the keyboard"),
    ];
    with_ai(&room, async |ai| {
        for (presses, answer, explanation) in answers {
            let user = user_presses(&room, presses);
            let told = ai.call("ask_to_apply", json!({ "layers": [] })).await.unwrap();
            assert_eq!(told["answer"], answer);
            assert!(told["explanation"].as_str().unwrap().contains(explanation), "{told:#}");
            user.join().unwrap();
        }
    });
}

/// The user applied `package` as the background, which runs on the PC or the keyboard.
fn background_applied(room: &Room, package: &str, runs_on: &str) {
    let mut applied = room.app.applied.lock().unwrap();
    applied.as_mut().unwrap().theme.background = serde_json::from_value(json!({ "package": package, "runs_on": runs_on })).unwrap();
}

/// Canvases, and nothing to draw them with.
fn canvases(room: &Room) -> [String; 2] {
    ["canvases/plasma-grid", "canvases/ink"].map(|name| changed_sample(&room.library(), name, &[]))
}

#[test]
fn another_background_runs_where_the_users_runs() {
    let room = asking_room("asking-where-it-runs");
    let [first, second] = canvases(&room);
    let photo = "background.local.user.other";
    let runs = [(first.as_str(), "host", second.as_str(), "host"), (&first, "keyboard", &second, "keyboard"), (&first, "host", &first, "host"), (&first, "host", photo, "keyboard"), (&first, "host", glassdeck_proto::BUILT_IN_BACKGROUND, "keyboard")];
    with_ai(&room, async |ai| {
        for (now, runs_on, asked, expected) in runs {
            background_applied(&room, now, runs_on);
            let mut background = ai.call("keyboard", json!({})).await.unwrap()["background"].clone();
            assert_eq!(background["runs_on"], if runs_on == "host" { "pc" } else { "keyboard" });
            background["package"] = json!(asked);
            background.as_object_mut().unwrap().remove("runs_on");
            let change = shown_for(&room, ai, json!({ "background": background, "layers": [] })).await;
            assert_eq!(change["wanted"]["background"]["runs_on"], expected, "{asked} after {now} on the {runs_on}");
            let says_it_moves = change["sections"].to_string().contains("now_on_keyboard");
            assert_eq!(says_it_moves, runs_on != expected);
        }
    });
}

#[test]
fn an_ai_asks_where_the_background_runs_and_the_user_sees_that_it_moves() {
    let room = asking_room("asking-to-move");
    let [first, second] = canvases(&room);
    with_ai(&room, async |ai| {
        for (now, asked, difference) in [("keyboard", "pc", "now_on_pc"), ("host", "keyboard", "now_on_keyboard")] {
            background_applied(&room, &first, now);
            let same = shown_for(&room, ai, json!({ "background": { "package": first, "runs_on": asked } })).await;
            let rows = same["sections"][0]["rows"].as_array().unwrap();
            assert_eq!((rows.len(), rows[0]["differences"].as_array().unwrap().contains(&json!(difference))), (1, true), "{same:#}");
            assert_eq!(same["parts"], json!(["background"]));
            let other = shown_for(&room, ai, json!({ "background": { "package": second, "runs_on": asked } })).await;
            assert_eq!(other["sections"][0]["rows"][0]["differences"], json!(["added", difference]));
        }
    });
}

#[test]
fn an_ai_is_told_that_its_only_saved_while_the_keyboard_cant_get_it() {
    let room = asking_room("asking-saved");
    let older = KeyboardLink::Incompatible { keyboard: None, host: "0.1.0".into(), behind: glassdeck_api::Behind::Keyboard };
    let links = [(Some(KeyboardLink::Connected), "applied", "it's on the keyboard"), (Some(KeyboardLink::Unreachable), "saved", "when one connects"), (Some(older), "saved", "different versions"), (None, "saved", "glassdeckd isn't running")];
    with_ai(&room, async |ai| {
        let mut same = ai.call("keyboard", json!({})).await.unwrap();
        same.as_object_mut().unwrap().remove("notes");
        for (link, answer, explanation) in links {
            *room.app.link.lock().unwrap() = link;
            let user = user_presses(&room, vec![Pressed::Apply, Pressed::Applied]);
            let told = ai.call("ask_to_apply", json!({ "layers": [] })).await.unwrap();
            user.join().unwrap();
            assert_eq!(told["answer"], answer);
            assert!(told["explanation"].as_str().unwrap().contains(explanation), "{told:#}");

            let again = ai.call("ask_to_apply", same.clone()).await.unwrap();
            assert_eq!(again["answer"], "nothing_to_change");
            let on_keyboard = again["explanation"].as_str().unwrap().contains("All of this is already on the keyboard");
            assert_eq!(on_keyboard, answer == "applied", "{again:#}");
        }
    });
}

#[test]
fn an_ai_that_waited_too_long_gets_the_answer_when_it_asks_again() {
    let mut room = asking_room("asking-later");
    room.app.question = Arc::new(OpenQuestion::waiting_for(Duration::from_millis(100)));
    let asked = json!({ "layers": [] });
    with_ai(&room, async |ai| {
        assert_eq!(ai.call("ask_to_apply", asked.clone()).await.unwrap()["answer"], "not_yet");
        let shown = room.app.question.shown().expect("the dialog is still open");
        room.app.question.press(shown.id, Pressed::Close).unwrap();
        assert_eq!(ai.call("ask_to_apply", asked.clone()).await.unwrap()["answer"], "no");
        assert_eq!(room.app.shown.lock().unwrap().len(), 1, "the user was asked once");

        assert_eq!(ai.call("ask_to_apply", asked.clone()).await.unwrap()["answer"], "not_yet", "an answer is told once");
        let shown = room.app.question.shown().unwrap();
        room.app.question.press(shown.id, Pressed::Close).unwrap();
        add_layer(&room.library(), "music", &play_on("F8", "Music"));
        changed_sample(&room.library(), "widgets/clock", &[("keyboard.luau", "-- a new one\n")]);
        assert_eq!(ai.call("ask_to_apply", asked).await.unwrap()["answer"], "not_yet", "a new version is another question");
    });
}

/// The user presses that much later.
async fn press_after(room: &Room, wait: Duration, pressed: Pressed) {
    tokio::time::sleep(wait).await;
    let shown = room.app.question.shown().expect("the dialog is open");
    room.app.question.press(shown.id, pressed).unwrap();
}

#[test]
fn an_answer_while_the_same_is_asked_again_isnt_lost() {
    for (pressed, expected) in [(Pressed::Close, "no"), (Pressed::ShowInOverview, "shown_in_overview")] {
        let mut room = asking_room(&format!("asking-answered-{expected}"));
        room.app.question = Arc::new(OpenQuestion::waiting_for(Duration::from_millis(100)));
        with_ai(&room, async |ai| {
            assert_eq!(ai.call("ask_to_apply", json!({ "layers": [] })).await.unwrap()["answer"], "not_yet");
        });
        room.app.build_takes = Duration::from_millis(400);
        with_ai(&room, async |ai| {
            let mut second = Ai::start(room.connection_file()).await;
            let asked = json!({ "layers": [] });
            let press = press_after(&room, Duration::from_millis(200), pressed);
            let (first, second, ()) = tokio::join!(ai.call("ask_to_apply", asked.clone()), second.call("ask_to_apply", asked.clone()), press);
            assert_eq!([first, second].map(|told| told.unwrap()["answer"].clone()), [json!(expected), json!(expected)]);
        });
        assert!(room.app.question.shown().is_none(), "the dialog that was just closed is open again");
    }
}

#[test]
fn the_same_asked_twice_while_it_builds_is_one_question() {
    let mut room = asking_room("asking-building");
    room.app.build_takes = Duration::from_millis(400);
    with_ai(&room, async |ai| {
        let mut second = Ai::start(room.connection_file()).await;
        let asked = json!({ "layers": [] });
        let (first, second, ()) = tokio::join!(ai.call("ask_to_apply", asked.clone()), second.call("ask_to_apply", asked.clone()), press_after(&room, Duration::from_secs(2), Pressed::Close));
        assert_eq!([first, second].map(|told| told.unwrap()["answer"].clone()), [json!("no"), json!("no")]);
    });
}

/// Waits until the window was brought to the front that often.
async fn shown_times(room: &Room, times: usize) {
    let shown = async {
        while room.app.shown.lock().unwrap().len() < times {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), shown).await.expect("asking again brings the window to the front again");
}

#[test]
fn the_same_question_waits_for_the_answer_and_another_is_refused() {
    let room = asking_room("asking-twice");
    let asked = json!({ "layers": [] });
    with_ai(&room, async |ai| {
        let user = user_presses(&room, Vec::new());
        let mut second = Ai::start(room.connection_file()).await;
        let mut third = Ai::start(room.connection_file()).await;
        let answers = async {
            let shown = tokio::task::spawn_blocking(move || user.join().unwrap()).await.unwrap();
            let refused = third.call("ask_to_apply", json!({ "fn_layers": [] , "layers": [{ "id": "layer.local.user.desk", "controlled": false }] })).await.unwrap_err();
            assert!(refused.contains("already asking"), "{refused}");
            shown_times(&room, 2).await;
            room.app.question.press(shown.id, Pressed::Close).unwrap();
        };
        let again = async {
            while room.app.question.shown().is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            second.call("ask_to_apply", asked.clone()).await
        };
        let (first, second, ()) = tokio::join!(ai.call("ask_to_apply", asked.clone()), again, answers);
        assert_eq!((&first.unwrap()["answer"], &second.unwrap()["answer"]), (&json!("no"), &json!("no")));
    });
    let shown = room.app.shown.lock().unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].id, shown[1].id);
}
