//! An AI program's side: the real `glassdeck mcp` against the app's real server, over a library of the samples.

mod asking;
mod keyboard;
mod layers;
mod pictures;
mod running;
mod script_log;
mod writing;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use glassdeck_mcp::ApiKind;
use glassdeck_package::{DeckManifest, QualifiedId};
use serde_json::{Value, json};
use tauri::async_runtime::{JoinHandle, block_on, spawn};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf, duplex, split};

use super::{Answers, server};
use crate::apply_request::{ApplyQuestion, OpenQuestion};
use crate::check::Folders;
use glassdeck_api::KeyboardLink;

use crate::glassdeckd::GlassdeckdError;
use crate::boards::{Workshop, build_ahead};
use crate::native::native_for_tests;
use crate::projects::{AppliedSetup, RunningApp};

/// Tests that run together share one queue for pictures.
const ANSWER_WITHIN: Duration = Duration::from_mins(3);
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

/// A test's own folder, with a `library` and a `project` in it.
struct Room {
    folder: PathBuf,
    native: PathBuf,
    app: App,
}

/// Every id that the app was told changed.
#[derive(Clone, Default)]
struct Changed(Arc<Mutex<Vec<String>>>);

/// The app's side of a room.
#[derive(Clone, Default)]
struct App {
    changed: Changed,
    /// None while glassdeckd isn't running
    applied: Arc<Mutex<Option<AppliedSetup>>>,
    /// The same
    script_log: Arc<Mutex<Option<glassdeck_api::ScriptLog>>>,
    question: Arc<OpenQuestion>,
    /// Every question the user was shown
    shown: Arc<Mutex<Vec<ApplyQuestion>>>,
    /// Why the keyboard can't be asked for anything, if it can't
    keyboard_problem: Arc<Mutex<Option<&'static str>>>,
    /// None while glassdeckd isn't running
    link: Arc<Mutex<Option<KeyboardLink>>>,
    /// How long building for the keyboard takes, before what `builds_in` does
    build_takes: Duration,
    /// None in a test that builds nothing for the keyboard
    builds_in: Option<BuildsIn>,
}

#[derive(Clone)]
struct BuildsIn {
    library: PathBuf,
    outbox: PathBuf,
    native: PathBuf,
}

impl RunningApp for App {
    fn check_idle(&self, _: &QualifiedId) -> anyhow::Result<()> {
        Ok(())
    }

    fn library_changed(&self, ids: &[QualifiedId]) {
        self.changed.0.lock().unwrap().extend(ids.iter().map(|id| id.as_str().to_owned()));
    }

    fn applied(&self) -> anyhow::Result<AppliedSetup> {
        self.applied.lock().unwrap().clone().ok_or_else(|| super::not_known("what the keyboard shows", &GlassdeckdError::NotRunning))
    }

    fn script_log(&self) -> anyhow::Result<glassdeck_api::ScriptLog> {
        self.script_log.lock().unwrap().clone().ok_or_else(|| super::not_known("what the applied scripts printed", &GlassdeckdError::NotRunning))
    }

    fn check_can_apply(&self) -> anyhow::Result<()> {
        self.keyboard_problem.lock().unwrap().map_or(Ok(()), |why| Err(anyhow::anyhow!(why)))
    }

    fn keyboard_link(&self) -> anyhow::Result<KeyboardLink> {
        self.link.lock().unwrap().clone().ok_or_else(|| super::not_known("whether the keyboard is connected", &GlassdeckdError::NotRunning))
    }

    fn build(&self, theme: &glassdeck_api::Theme, packages: &std::collections::BTreeSet<String>) -> anyhow::Result<()> {
        std::thread::sleep(self.build_takes);
        let Some(BuildsIn { library, outbox, native }) = &self.builds_in else { return Ok(()) };
        let workshop = Workshop::open(library, outbox.clone(), native.clone(), Default::default());
        build_ahead(theme, packages, workshop?)
    }

    fn open_question(&self) -> &OpenQuestion {
        &self.question
    }

    fn show_question(&self, question: &ApplyQuestion) {
        self.shown.lock().unwrap().push(question.clone());
    }
}

impl Room {
    fn new(name: &str) -> Self {
        Self::with_checkers(name, PathBuf::new())
    }

    fn with_checkers(name: &str, native: PathBuf) -> Self {
        let folder = std::env::temp_dir().join(format!("glassdeck-mcp-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let room = Self { folder, native, app: App::default() };
        fs::create_dir_all(room.library()).unwrap();
        fs::create_dir_all(room.project()).unwrap();
        room
    }

    fn library(&self) -> PathBuf {
        self.folder.join("Glassdeck").join("library")
    }

    fn project(&self) -> PathBuf {
        self.folder.join("project")
    }

    fn connection_file(&self) -> PathBuf {
        self.folder.join("mcp.json")
    }

    fn folders(&self) -> Folders {
        Folders { library: self.library(), native: self.native.clone(), scratch: self.folder.join("scratch") }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Copies a sample from `content/` into `into`, named by its id as the library does. Returns that id.
fn add_sample(into: &Path, sample: &str) -> String {
    let from = Path::new(REPO).join("content").join(sample);
    let (manifest, _) = DeckManifest::read(&from).unwrap();
    let id = QualifiedId::new(manifest.kind, &manifest.id).to_string();
    copy(&from, &into.join(&id));
    id
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() { copy(&path, &target) } else { fs::copy(&path, &target).map(drop).unwrap() }
    }
}

const MUSIC: &str = "layer.local.user.music";

fn add_layer(into: &Path, name: &str, manifest: &Value) {
    let folder = into.join(format!("layer.local.user.{name}"));
    let mut manifest = manifest.clone();
    manifest["id"] = json!(format!("local.user.{name}"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
}

/// A layer whose one sub-layer has `slots`.
fn layer(title: &str, sets: &Value, slots: &Value) -> Value {
    let sub_layers = json!([{ "name": "main", "type": "fixed", "on_by_default": true, "slots": slots }]);
    layer_with(title, sets, &sub_layers)
}

fn layer_with(title: &str, sets: &Value, sub_layers: &Value) -> Value {
    json!({
        "format": 1, "api": glassdeck_package::API, "title": title, "version": "1.0.0", "type": "layer",
        "details": { "format": 1, "sets": sets, "sub_layers": sub_layers }
    })
}

fn empty_layer(title: &str) -> Value {
    layer(title, &json!({}), &json!({}))
}

/// Adds a key drawn from a picture to the key set in `folder`.
fn design_key(folder: &Path, id: &str) {
    let look = folder.join("assets/keyboard/look.svg");
    fs::create_dir_all(look.parent().unwrap()).unwrap();
    fs::write(look, r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><path d="M0 0h8v8H0z"/></svg>"#).unwrap();
    let file = folder.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["details"]["designed"] = json!([{ "id": id, "title": "Designed", "look": "look.svg" }]);
    fs::write(file, manifest.to_string()).unwrap();
}

/// An AI program that has only been told to run `glassdeck mcp`.
struct Ai {
    say: WriteHalf<DuplexStream>,
    hear: Lines<BufReader<ReadHalf<DuplexStream>>>,
    asked: u32,
}

impl Ai {
    async fn start(connection_file: PathBuf) -> Self {
        let (ours, theirs) = duplex(64 * 1024);
        let (input, output) = split(theirs);
        spawn(glassdeck::mcp::serve(connection_file, input, output));
        let (hear, say) = split(ours);
        let mut ai = Self { say, hear: BufReader::new(hear).lines(), asked: 0 };
        let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } });
        assert_eq!(ai.ask("initialize", hello).await["result"]["serverInfo"]["name"], "glassdeck");
        ai.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
        ai
    }

    async fn send(&mut self, message: &Value) {
        self.say.write_all(format!("{message}\n").as_bytes()).await.unwrap();
    }

    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": self.asked, "method": method, "params": params })).await;
        let answer = tokio::time::timeout(ANSWER_WITHIN, self.hear.next_line()).await.expect("no answer");
        serde_json::from_str(&answer.unwrap().expect("glassdeck mcp stopped")).unwrap()
    }

    /// The tool's answer, or what the AI is told instead.
    async fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let answer = self.ask("tools/call", json!({ "name": tool, "arguments": arguments })).await;
        if let Some(message) = answer["error"]["message"].as_str() {
            return Err(message.to_owned());
        }
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        if answer["result"]["isError"] == true { Err(text.to_owned()) } else { Ok(serde_json::from_str(text).unwrap()) }
    }

    async fn check(&mut self, target: &str) -> Value {
        self.call("check", json!({ "target": target })).await.unwrap()
    }
}

async fn open_app(room: &Room) -> JoinHandle<anyhow::Result<()>> {
    let (answers, file) = (Answers { folders: room.folders(), app: Box::new(room.app.clone()) }, room.connection_file());
    let _ = fs::remove_file(&file);
    let app = spawn(async move { server::serve(answers, &file).await });
    while !room.connection_file().is_file() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    app
}

fn problem_at(report: &Value, file: &str, line: u32, message: &str) {
    let problems = report["problems"].as_array().unwrap();
    let found = problems.iter().any(|p| p["file"] == file && p["line"] == line && p["message"].as_str().unwrap().contains(message));
    assert!(found, "no {message:?} at {file}:{line} in {report:#}");
}

#[test]
fn an_ai_lists_the_library_and_sees_why_something_cant_be_read() {
    let room = Room::new("list");
    let clock = add_sample(&room.library(), "widgets/clock");
    let broken = add_sample(&room.library(), "effects/ripple");
    fs::write(room.library().join(&broken).join("manifest.json"), "{ \"format\": 1,").unwrap();
    fs::create_dir(room.library().join("widget.local.user.empty")).unwrap();
    add_layer(&room.library(), "music", &empty_layer("Music"));
    let mut later = empty_layer("Later");
    later["details"]["format"] = json!(99);
    add_layer(&room.library(), "later", &later);
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let tools = ai.ask("tools/list", json!({})).await;
        let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["list", "read", "api_types", "check", "make", "copy", "import", "keyboard", "picture", "keyboard_picture", "run", "test_controller", "script_log", "ask_to_apply"]);

        let listed = ai.call("list", json!({})).await.unwrap();
        let item = |id: &str| listed["items"].as_array().unwrap().iter().find(|item| item["id"] == id).unwrap_or_else(|| panic!("no {id} in {listed:#}")).clone();
        assert_eq!(listed["items"].as_array().unwrap().len(), 5);
        assert_eq!((item(&clock)["type"].as_str(), item(&clock)["title"].as_str()), (Some("widget"), Some("Clock")));
        assert!(item(&clock)["version"].is_string());
        assert_eq!(item(MUSIC), json!({ "id": MUSIC, "type": "layer", "title": "Music", "version": "1.0.0" }));
        assert_eq!(item(&broken)["type"], "effect");
        assert!(item(&broken)["unreadable"].as_str().unwrap().contains("EOF"));
        assert!(item("layer.local.user.later")["unreadable"].as_str().unwrap().contains("99"));
        for listed in listed["items"].as_array().unwrap().iter().filter(|item| item["unreadable"].is_null()) {
            assert!(ai.call("read", json!({ "id": listed["id"] })).await.is_ok(), "listed but not read: {listed}");
        }
        assert!(item("widget.local.user.empty")["unreadable"].as_str().unwrap().contains("manifest.json"));
        app.abort();
    });
}

#[test]
fn an_ai_reads_the_files_of_a_package() {
    let room = Room::new("read");
    let clock = add_sample(&room.library(), "widgets/clock");
    let assets = room.library().join(&clock).join("assets/keyboard");
    fs::create_dir_all(&assets).unwrap();
    fs::write(assets.join("dot.png"), [0x89, b'P', b'N', b'G', 0, 1]).unwrap();
    fs::write(assets.join("large.txt"), "x".repeat(256 * 1024 + 1)).unwrap();
    fs::write(assets.join("limit.txt"), "x".repeat(256 * 1024)).unwrap();
    add_layer(&room.library(), "music", &empty_layer("Music"));
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let read = ai.call("read", json!({ "id": clock })).await.unwrap();
        let file = |name: &str| read["files"].as_array().unwrap().iter().find(|file| file["name"] == name).unwrap_or_else(|| panic!("no {name}")).clone();
        let script = fs::read_to_string(room.library().join(&clock).join("keyboard.luau")).unwrap();
        assert_eq!(file("keyboard.luau"), json!({ "name": "keyboard.luau", "size": script.len(), "text": script }));
        assert_eq!(file("assets/keyboard/dot.png"), json!({ "name": "assets/keyboard/dot.png", "size": 6 }));
        assert_eq!(file("assets/keyboard/large.txt"), json!({ "name": "assets/keyboard/large.txt", "size": 256 * 1024 + 1 }));
        assert!(file("assets/keyboard/limit.txt")["text"].is_string());

        let layer = ai.call("read", json!({ "id": MUSIC })).await.unwrap();
        assert!(layer["files"][0]["text"].as_str().unwrap().contains("Music"));
        for wrong in ["widget.local.user.nope", "nope", "../library", "C:\\Windows"] {
            assert!(ai.call("read", json!({ "id": wrong })).await.is_err(), "{wrong} was read");
        }
        app.abort();
    });
}

#[test]
fn an_ai_gets_types_and_an_example_that_passes_for_every_kind() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("types", native);
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        for kind in ApiKind::ALL {
            let answer = ai.call("api_types", json!({ "kind": kind })).await.unwrap();
            assert!(!answer["types"].as_array().unwrap().is_empty(), "{kind:?}");
            let project = room.project().join(format!("{kind:?}"));
            for file in answer["example"].as_array().unwrap() {
                let path = project.join(file["path"].as_str().unwrap());
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, file["text"].as_str().unwrap()).unwrap();
            }
            let report = ai.check(project.to_str().unwrap()).await;
            assert_eq!(report["problems"], json!([]), "{kind:?}");
            assert!(!report["checked"].as_array().unwrap().is_empty(), "{kind:?}");
        }
        app.abort();
    });
}

#[test]
fn an_ai_finds_unknown_keys_and_old_names_in_a_key_set() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("key-names", native);
    let folder = room.project().join("key_set.local.user.media");
    copy(&Path::new(REPO).join("content/key-sets/media"), &folder);
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        for (line, says) in [
            ("keyboard.send(keyboard.keys.PlayPuase)", "PlayPuase"),
            ("keyboard.send(\"KC_F13\")", "KC_F13"),
            ("script.send(\"KC_F13\")", "script.send is now keyboard.send"),
            ("keyboard.send(keyboard.keys.LeftFn)", "LeftFn"),
        ] {
            fs::write(folder.join("keyboard.luau"), format!("script.actions.play.on_pressed(function()\n    {line}\nend)\n")).unwrap();
            problem_at(&ai.check(folder.to_str().unwrap()).await, "keyboard.luau", 2, says);
        }
        fs::write(folder.join("config.luau"), "\nkey(\"play\", \"Play\")\n").unwrap();
        problem_at(&ai.check(folder.to_str().unwrap()).await, "config.luau", 2, "key(...) is now action(...)");
        app.abort();
    });
}

#[test]
fn an_ai_finds_a_packages_mistakes_at_their_file_and_line() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("mistakes", native);
    let project = room.project();
    let fine = add_sample(&project, "widgets/clock");
    let broken = |sample: &str, name: &str, file: &str, text: &str| {
        let folder = project.join(name);
        copy(&Path::new(REPO).join("content").join(sample), &folder);
        fs::write(folder.join(file), text).unwrap();
        folder.to_str().unwrap().to_owned()
    };
    let typed = broken("widgets/clock", "typed", "keyboard.luau", "script.on_draw(function(ui: Ui)\n    local wrong: number = \"text\"\nend)\n");
    let crashing = broken("widgets/clock", "crashing", "config.luau", "local a: any = nil\nprint(a.b)\n");
    let built_in = broken("key-sets/media", "built-in", "config.luau", "\n\naction(\"a\", { titl = \"x\" } :: any)\n");
    let looping = broken("widgets/clock", "looping", "config.luau", "while true do end\n");
    let canvas = broken("canvases/gradient", "canvas", "canvas.slang", "import glassdeck;\n\nfloat broken( { return nope; }\n");
    let effect = broken("effects/ripple", "effect", "effect.slang", "import glassdeck;\nfloat broken( { return nope; }\n");
    let manifest = broken("widgets/clock", "manifest", "manifest.json", "{\n  \"format\": 1,\n  \"title\" \n}");
    let field = broken("widgets/clock", "field", "manifest.json", "{\n  \"format\": 1,\n  \"id\": \"local.user.a\",\n  \"title\": 5,\n  \"version\": \"1.0.0\",\n  \"type\": \"widget\"\n}");
    let missing = broken("widgets/clock", "missing", "notes.txt", "");
    fs::remove_file(Path::new(&missing).join("keyboard.luau")).unwrap();
    let clash = room.folder.join("alone/clash");
    copy(&Path::new(REPO).join("content/key-sets/media"), &clash);
    design_key(&clash, "play");
    let in_library = add_sample(&room.library(), "widgets/weather");
    fs::write(room.library().join(&in_library).join("keyboard.luau"), "local wrong: number = \"text\"\n").unwrap();
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let report = ai.check(project.join(&fine).to_str().unwrap()).await;
        assert_eq!(report["problems"], json!([]));
        assert_eq!(report["checked"][0]["in"], fine);
        problem_at(&ai.check(&typed).await, "keyboard.luau", 2, "'number'");
        problem_at(&ai.check(&crashing).await, "config.luau", 2, "attempt to index nil");
        problem_at(&ai.check(&built_in).await, "config.luau", 3, "bad argument");
        let stopped = ai.check(&looping).await;
        assert_eq!(stopped["problems"].as_array().unwrap().len(), 1, "{stopped:#}");
        let shader = ai.check(&canvas).await;
        problem_at(&shader, "canvas.slang", 3, "unexpected");
        assert_eq!(shader["checked"][0]["files"], json!(["manifest.json", "canvas.slang"]), "the check stops at the shader");
        let clash = ai.check(clash.to_str().unwrap()).await;
        assert!(clash["problems"][0]["message"].as_str().unwrap().contains("the designed key play has the id of an action"), "{clash:#}");
        assert_eq!(clash["checked"][0]["files"], json!(["manifest.json", "keyboard.luau", "config.luau"]));
        problem_at(&ai.check(&effect).await, "effect.slang", 2, "unexpected");
        problem_at(&ai.check(&manifest).await, "manifest.json", 4, "expected");
        problem_at(&ai.check(&field).await, "manifest.json", 4, "string");
        let missing = ai.check(&missing).await;
        assert!(missing["problems"][0]["message"].as_str().unwrap().contains("keyboard.luau"), "{missing:#}");
        problem_at(&ai.check(&in_library).await, "keyboard.luau", 1, "'number'");

        let all = ai.check(project.to_str().unwrap()).await;
        assert_eq!(all["checked"].as_array().unwrap().len(), 10, "{all:#}");
        let says = |text: &str| all["problems"].as_array().unwrap().iter().any(|p| p["message"].as_str().unwrap().contains(text));
        assert!(says("the folders crashing and looping have the same id"), "{all:#}");
        for wrong in ["project", "C:\\no\\such\\folder", room.folder.to_str().unwrap()] {
            assert!(ai.call("check", json!({ "target": wrong })).await.is_err(), "{wrong} was checked");
        }
        app.abort();
    });
}

#[test]
fn an_ai_gets_a_manifest_mistakes_type_field_and_value() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("fields", native);
    let clock = room.project().join(add_sample(&room.project(), "widgets/clock"));
    let manifest = clock.join("manifest.json");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace("\"version\": \"1.0.0\"", "\"version\": \"1.x\"")).unwrap();
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let report = ai.check(clock.to_str().unwrap()).await;
        assert_eq!(report["problems"][0]["error"], json!({ "type": "invalid_version", "field": "version", "value": "1.x" }), "{report:#}");
        problem_at(&report, "manifest.json", 7, "1.x");
        app.abort();
    });
}

#[test]
fn the_editor_and_the_ai_tools_give_a_mistake_the_same_file_and_line() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("same-line", native.clone());
    let id = add_sample(&room.library(), "widgets/clock");
    let folder = room.library().join(&id);
    fs::write(folder.join("host.luau"), "\n\nlocal wrong: number = \"text\"\n").unwrap();
    let luau = glassdeck_luau_check::LuauChecker::load(&native).unwrap();
    let in_editor = glassdeck_slang::pack::widget_problems(&luau, &folder).unwrap().check.lines();
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let report = ai.check(&id).await;
        let by_ai = report["problems"].as_array().unwrap().iter().map(|p| {
            format!("{}:{}:{}: {}", p["file"].as_str().unwrap(), p["line"], p["column"], p["message"].as_str().unwrap())
        });
        assert_eq!(by_ai.collect::<Vec<_>>(), in_editor);
        assert!(in_editor[0].starts_with("host.luau:3:"), "{in_editor:?}");
        app.abort();
    });
}

#[test]
fn an_ai_sees_every_unknown_name_in_a_layer_at_once() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("layers", native);
    let media = add_sample(&room.library(), "key-sets/media");
    let shortcuts = add_sample(&room.library(), "key-sets/shortcuts");
    let own = add_sample(&room.project(), "key-sets/shortcuts");
    fs::write(room.project().join(&own).join("config.luau"), "action(\"mine\", \"Mine\")\n").unwrap();
    fs::write(room.project().join(&own).join("keyboard.luau"), "").unwrap();
    let nowhere = "key_set.local.user.nowhere";
    let wrong = layer("Wrong", &json!({ &media: {}, nowhere: {} }), &json!({
        "F7": { "set": media, "id": "plya", "type": "action" },
        "F8": { "set": nowhere, "id": "a", "type": "action" },
        "KC_F9": { "set": media, "id": "play", "type": "action" },
        "Pause": { "set": media, "id": "play", "type": "action" },
        "F11": { "set": media, "id": "play", "type": "visual" },
        "F10": { "set": shortcuts, "id": "mine", "type": "action" },
    }));
    let right = layer("Right", &json!({ &media: {}, &own: {} }), &json!({
        "F7": { "set": media, "id": "play", "type": "action" },
        "F3": { "set": own, "id": "mine", "type": "action" }
    }));
    add_layer(&room.project(), "wrong", &wrong);
    add_layer(&room.project(), "right", &right);
    add_layer(&room.library(), "right", &right);
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let report = ai.check(room.project().to_str().unwrap()).await;
        let problems = report["problems"].as_array().unwrap();
        let found: BTreeMap<String, &Value> = problems.iter().map(|p| (format!("{} {}", p["in"].as_str().unwrap().trim_start_matches("layer.local.user."), p["key"].as_str().unwrap_or("-")), p)).collect();
        assert_eq!(found.keys().collect::<Vec<_>>(), ["wrong -", "wrong F10", "wrong F11", "wrong F7", "wrong KC_F9", "wrong Pause"], "{report:#}");
        assert!(found["wrong -"]["message"].as_str().unwrap().contains(nowhere));
        assert!(found["wrong F7"]["message"].as_str().unwrap().contains("no action plya; it has mute"));
        assert!(found["wrong F11"]["message"].as_str().unwrap().contains("write \"type\": \"action\""));
        assert!(found["wrong KC_F9"]["message"].as_str().unwrap().contains("Use F9"));
        assert_eq!(found["wrong Pause"]["severity"], "warning");

        let library = ai.check("layer.local.user.right").await;
        assert_eq!(library["problems"].as_array().unwrap().len(), 1, "the library's own set has no key mine: {library:#}");
        assert_eq!(library["problems"][0]["key"], "F3");
        app.abort();
    });
}

#[test]
fn an_ai_is_told_to_open_glassdeck_when_its_closed() {
    let room = Room::new("closed");
    block_on(async {
        let mut ai = Ai::start(room.connection_file()).await;
        assert!(ai.call("list", json!({})).await.unwrap_err().contains("open Glassdeck"), "before it was ever open");
        let app = open_app(&room).await;
        assert!(ai.call("list", json!({})).await.is_ok(), "once it opens");
        app.abort();
        let _ = app.await;
        assert!(ai.call("list", json!({})).await.unwrap_err().contains("open Glassdeck"), "after it closed");
        let app = open_app(&room).await;
        assert!(ai.call("list", json!({})).await.is_ok(), "once it opens again");

        let mut connection: Value = serde_json::from_slice(&fs::read(room.connection_file()).unwrap()).unwrap();
        connection["token"] = json!("wrong");
        fs::write(room.connection_file(), connection.to_string()).unwrap();
        assert!(ai.call("list", json!({})).await.unwrap_err().contains("wrong token"));
        app.abort();
    });
}

#[test]
fn the_tools_that_read_change_no_file() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("unchanged", native);
    for folder in [room.library(), room.project()] {
        add_sample(&folder, "widgets/clock");
        add_sample(&folder, "canvases/gradient");
        add_sample(&folder, "key-sets/media");
        add_layer(&folder, "music", &empty_layer("Music"));
    }
    let before = [files_of(&room.library()), files_of(&room.project())];
    block_on(async {
        let app = open_app(&room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        let listed = ai.call("list", json!({})).await.unwrap();
        for item in listed["items"].as_array().unwrap() {
            ai.call("read", json!({ "id": item["id"] })).await.unwrap();
            ai.call("check", json!({ "target": item["id"] })).await.unwrap();
        }
        for kind in ApiKind::ALL {
            ai.call("api_types", json!({ "kind": kind })).await.unwrap();
        }
        ai.call("check", json!({ "target": room.project() })).await.unwrap();
        app.abort();
    });
    assert!(before == [files_of(&room.library()), files_of(&room.project())]);
    assert_eq!(fs::read_dir(room.folder.join("scratch")).unwrap().count(), 0, "the scratch folder is emptied");
}

type FileState = (Vec<u8>, SystemTime);

fn files_of(folder: &Path) -> BTreeMap<PathBuf, FileState> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_of(&path));
        } else {
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            files.insert(path.clone(), (fs::read(&path).unwrap(), modified));
        }
    }
    files
}
