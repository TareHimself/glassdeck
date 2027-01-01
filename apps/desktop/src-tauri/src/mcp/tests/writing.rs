//! What an AI can write: starters, copies and imports.

use trash::os_limited;

use super::pictures::apply;
use super::*;
use crate::projects::{self, recover};

const CLOCK: &str = "widget.local.user.clock";
const MEDIA: &str = "key_set.local.user.media";
const PICTURE: &str = "assets/keyboard/dot.png";
const DOT: [u8; 6] = [0x89, b'P', b'N', b'G', 0, 1];

/// A room whose library has the clock with a picture, the media keys and a layer that uses them.
fn stocked(name: &str, native: PathBuf) -> Room {
    let room = Room::with_checkers(name, native);
    add_sample(&room.library(), "widgets/clock");
    write(&room.library().join(CLOCK).join(PICTURE), DOT);
    add_sample(&room.library(), "key-sets/media");
    add_layer(&room.library(), "music", &music("Music"));
    room
}

fn music(name: &str) -> Value {
    layer(name, &json!({ MEDIA: {} }), &json!({ "F7": { "set": MEDIA, "id": "play", "type": "action" } }))
}

pub(super) fn write(file: &Path, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

/// Adds a line to the clock's script in `root`, which still passes `check`.
fn add_line(root: &Path, line: &str) {
    let file = root.join(CLOCK).join("keyboard.luau");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(file, format!("{text}{line}\n")).unwrap();
}

pub(super) fn bytes_of(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let files = files_of(folder).into_iter();
    files.map(|(path, (bytes, _))| (path.strip_prefix(folder).unwrap().to_owned(), bytes)).collect()
}

fn text(folder: &Path) -> &str {
    folder.to_str().unwrap()
}

/// The room's own things in the Recycle Bin, which spells out a path that Windows had shortened (`RUNNER~1`).
fn binned(room: &Room) -> Vec<trash::TrashItem> {
    let name = room.folder.file_name().unwrap();
    os_limited::list().unwrap().into_iter().filter(|item| item.original_parent.iter().any(|part| part == name)).collect()
}

fn empty_bin_of(room: &Room) {
    os_limited::purge_all(binned(room)).unwrap();
}

/// Runs `go` for an AI connected to the room's app.
pub(super) fn with_ai(room: &Room, go: impl AsyncFnOnce(&mut Ai)) {
    block_on(async {
        let app = open_app(room).await;
        let mut ai = Ai::start(room.connection_file()).await;
        go(&mut ai).await;
        app.abort();
    });
    empty_bin_of(room);
}

async fn copy_all(ai: &mut Ai, room: &Room) {
    ai.call("copy", json!({ "folder": room.project(), "ids": [CLOCK, MEDIA, "layer.local.user.music"] })).await.unwrap();
}

async fn import(ai: &mut Ai, room: &Room) -> Value {
    ai.call("import", json!({ "folder": room.project() })).await.unwrap()
}

async fn import_over(ai: &mut Ai, room: &Room, revision: &Value) -> Value {
    ai.call("import", json!({ "folder": room.project(), "replace": { CLOCK: revision } })).await.unwrap()
}

fn assert_same(answer: &Value, expected: &Value) {
    assert_eq!(answer, expected, "{answer:#}");
}

#[test]
fn an_ai_makes_a_starter_of_every_kind_that_passes_check() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("make", native);
    with_ai(&room, async |ai| {
        for kind in ApiKind::ALL {
            let folder = room.project().join(format!("{kind:?}"));
            let made = ai.call("make", json!({ "folder": folder, "kind": kind, "title": "Night light" })).await.unwrap();
            let files = made["files"].as_array().unwrap();
            assert!(!files.is_empty() && files.iter().all(|file| folder.join(file.as_str().unwrap()).is_file()), "{made:#}");
            let report = ai.check(text(&folder)).await;
            assert_eq!(report["problems"], json!([]), "{kind:?}");
            assert_eq!(report["checked"][0]["in"], made["id"]);
        }
        let own = ai.call("make", json!({ "folder": room.project().join("own"), "kind": "widget", "title": "日本", "id": "local.me.tide" })).await.unwrap();
        assert_eq!(own["id"], "widget.local.me.tide");
    });
}

#[test]
fn making_writes_nothing_over_an_item_or_in_glassdecks_data() {
    let room = stocked("make-refused", PathBuf::new());
    with_ai(&room, async |ai| {
        let clock = |folder: PathBuf, title: &str| json!({ "folder": folder, "kind": "widget", "title": title });
        ai.call("make", clock(room.project(), "Tides")).await.unwrap();
        fs::rename(room.project().join("widget.local.user.tides"), room.project().join("tides")).unwrap();
        ai.call("make", json!({ "folder": room.project(), "kind": "layer", "title": "Desk" })).await.unwrap();
        let before = files_of(&room.folder);
        let data = room.library().parent().unwrap().to_owned();
        for (wrong, why) in [
            (clock(room.project(), "Tides"), "already"),
            (clock(room.project().join("tides"), "Waves"), "itself a package"),
            (json!({ "folder": room.project(), "kind": "layer", "title": "Desk" }), "already"),
            (clock(room.project(), "Clock"), "library already has"),
            (json!({ "folder": room.project(), "kind": "layer", "title": "Music" }), "library already has"),
            (clock(data.join("new"), "Tides"), "Glassdeck's own data"),
            (clock(room.project().join("..").join("GLASSDECK").join("library"), "Tides"), "Glassdeck's own data"),
            (json!({ "folder": "project", "kind": "widget", "title": "Tides" }), "full path"),
            (clock(room.project(), " "), "title"),
        ] {
            let refused = ai.call("make", wrong.clone()).await.expect_err(&format!("{wrong}"));
            assert!(refused.contains(why), "{refused}");
        }
        assert!(before == files_of(&room.folder), "a refused make wrote something");
    });
}

#[test]
fn an_ai_copies_packages_with_every_file_the_same() {
    let room = stocked("copy", PathBuf::new());
    write(&room.library().join(CLOCK).join(".git/config"), "the user's own");
    with_ai(&room, async |ai| {
        let project = room.project().join("new");
        let copied = ai.call("copy", json!({ "folder": project, "ids": [CLOCK, "layer.local.user.music", CLOCK] })).await.unwrap();
        let mut library = bytes_of(&room.library());
        library.retain(|path, _| !path.starts_with(MEDIA) && !path.starts_with(Path::new(CLOCK).join(".git")));
        assert!(bytes_of(&project) == library, "{copied:#}");
        let files = copied["files"].as_array().unwrap();
        assert_eq!(files.len(), library.len());
        assert!(files.contains(&json!(format!("{CLOCK}/{PICTURE}"))) && files.contains(&json!("layer.local.user.music/manifest.json")), "{copied:#}");
    });
}

#[test]
fn copying_writes_nothing_if_one_item_cant_be_copied() {
    let room = stocked("copy-refused", PathBuf::new());
    with_ai(&room, async |ai| {
        ai.call("copy", json!({ "folder": room.project(), "ids": [CLOCK] })).await.unwrap();
        let before = files_of(&room.folder);
        let data = room.library().parent().unwrap().join("new");
        for (folder, ids, why) in [
            (room.project(), json!([MEDIA, CLOCK]), "already"),
            (room.project(), json!([MEDIA, "widget.local.user.nope"]), "the library has no widget.local.user.nope"),
            (room.project(), json!([MEDIA, "layer.local.user.nope"]), "the library has no layer.local.user.nope"),
            (room.project(), json!([]), "nothing to copy"),
            (data, json!([MEDIA]), "Glassdeck's own data"),
        ] {
            let refused = ai.call("copy", json!({ "folder": folder, "ids": ids })).await.expect_err(why);
            assert!(refused.contains(why), "{refused}");
        }
        assert!(before == files_of(&room.folder), "a refused copy wrote something");
    });
}

#[test]
fn an_ai_imports_several_items_at_once_and_is_told_what_happened_to_each() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("import", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        ai.call("make", json!({ "folder": room.project(), "kind": "widget", "title": "Tides" })).await.unwrap();
        fs::rename(room.project().join("widget.local.user.tides"), room.project().join("tides")).unwrap();
        add_layer(&room.project(), "desk", &music("Desk"));
        add_line(&room.project(), "-- by the AI");
        let answer = import(ai, &room).await;
        assert_same(&answer, &json!({ "result": "imported", "added": ["layer.local.user.desk", "widget.local.user.tides"], "replaced": [CLOCK], "same": [MEDIA, "layer.local.user.music"] }));
        let mut project = bytes_of(&room.project());
        for (path, bytes) in std::mem::take(&mut project) {
            project.insert(path.strip_prefix("tides").map_or(path.clone(), |rest| Path::new("widget.local.user.tides").join(rest)), bytes);
        }
        assert!(bytes_of(&room.library()) == project, "the library has the project's files");
        assert_eq!(*room.app.changed.0.lock().unwrap(), ["layer.local.user.desk", "widget.local.user.tides", CLOCK]);
        let again = import(ai, &room).await;
        assert_eq!(again["same"].as_array().unwrap().len(), 5, "{again:#}");

        add_line(&room.project(), "-- again");
        let alone = ai.call("import", json!({ "folder": room.project().join(CLOCK) })).await.unwrap();
        assert_eq!(alone["replaced"], json!([CLOCK]), "a copied package can also be imported by its own folder: {alone:#}");
    });
}

#[test]
fn one_mistake_stops_the_whole_import_with_the_list_that_check_gives() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("import-mistakes", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.project(), "local wrong: number = \"text\"");
        fs::remove_file(room.project().join(MEDIA).join("keyboard.luau")).unwrap();
        let mut typo = music("Typo");
        typo["details"]["sub_layers"][0]["slots"]["F7"]["id"] = json!("plya");
        add_layer(&room.project(), "typo", &typo);
        copy(&room.project().join(CLOCK), &room.project().join("same-id"));
        let before = files_of(&room.library());
        let answer = import(ai, &room).await;
        assert_eq!(answer["result"], "mistakes");
        assert_eq!(answer["problems"], ai.check(text(&room.project())).await["problems"]);
        assert!(answer["problems"].as_array().unwrap().len() >= 4, "{answer:#}");
        assert!(before == files_of(&room.library()));
    });
}

#[test]
fn an_import_stops_with_the_lines_that_the_user_changed() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("user-changed", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.library(), "-- by the user");
        write(&room.library().join(CLOCK).join(PICTURE), [1, 2, 3]);
        write(&room.library().join(CLOCK).join("assets/keyboard/new.txt"), "new\n");
        add_line(&room.project(), "-- by the AI");
        add_layer(&room.project(), "desk", &music("Desk"));
        let before = files_of(&room.library());
        let answer = import(ai, &room).await;
        assert_eq!((&answer["result"], &answer["items"][0]["id"], &answer["items"][0]["why"]), (&json!("library_differs"), &json!(CLOCK), &json!("user_changed")), "{answer:#}");
        let files = answer["items"][0]["files"].as_array().unwrap();
        assert_eq!(files[0], json!({ "name": PICTURE, "change": "changed" }));
        assert_eq!((&files[1]["change"], &files[2]["name"]), (&json!("added"), &json!("keyboard.luau")));
        let lines = files[2]["lines"].as_str().unwrap();
        assert!(lines.contains("\n+-- by the user") && !lines.contains("by the AI"), "{lines}");
        assert!(before == files_of(&room.library()));

        fs::remove_dir_all(room.library().join(CLOCK)).unwrap();
        copy(&room.project().join(CLOCK), &room.library().join(CLOCK));
        let manifest = room.library().join(CLOCK).join("manifest.json");
        let relaid: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        fs::write(&manifest, relaid.to_string()).unwrap();
        let script = room.library().join(CLOCK).join("keyboard.luau");
        let text = fs::read_to_string(&script).unwrap().replace("\r\n", "\n");
        fs::write(&script, text.replace('\n', "\r\n")).unwrap();
        assert_eq!(import(ai, &room).await["added"], json!(["layer.local.user.desk"]), "another manifest layout or line ending isn't a change");
    });
}

#[test]
fn an_import_stops_for_an_item_that_the_user_deleted() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("user-deleted", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        fs::remove_dir_all(room.library().join(CLOCK)).unwrap();
        add_layer(&room.project(), "desk", &music("Desk"));
        let before = files_of(&room.library());
        let answer = import(ai, &room).await;
        assert_eq!(answer["items"], json!([{ "id": CLOCK, "why": "user_deleted", "revision": "deleted" }]), "{answer:#}");
        assert!(before == files_of(&room.library()));
        assert_eq!(import_over(ai, &room, &json!("deleted")).await["added"], json!(["layer.local.user.desk", CLOCK]));
    });
}

#[test]
fn an_import_stops_for_an_item_that_the_project_never_had() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("never-copied", native);
    with_ai(&room, async |ai| {
        add_sample(&room.project(), "widgets/clock");
        write(&room.project().join(CLOCK).join(PICTURE), DOT);
        add_line(&room.project(), "-- by the AI");
        let before = files_of(&room.library());
        let answer = import(ai, &room).await;
        assert_eq!((&answer["items"][0]["id"], &answer["items"][0]["why"]), (&json!(CLOCK), &json!("never_copied")), "{answer:#}");
        let message = answer["message"].as_str().unwrap();
        assert!(message.contains("never copied") && !message.contains("user's changes"), "{message}");
        assert!(answer["items"][0]["files"][0]["lines"].as_str().unwrap().contains("\n--- by the AI"), "{answer:#}");
        assert!(before == files_of(&room.library()));
    });
}

#[test]
fn an_import_replaces_only_the_version_that_the_ai_names() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("replace", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.library(), "-- by the user");
        add_line(&room.project(), "-- by the AI");
        let first = import(ai, &room).await["items"][0]["revision"].clone();
        add_line(&room.library(), "-- by the user again");
        let stopped = import_over(ai, &room, &first).await;
        assert_eq!(stopped["result"], "library_differs", "{stopped:#}");
        let done = import_over(ai, &room, &stopped["items"][0]["revision"]).await;
        assert_eq!(done["replaced"], json!([CLOCK]), "{done:#}");
        assert!(bytes_of(&room.library()) == bytes_of(&room.project()));

        let unknown = ai.call("import", json!({ "folder": room.project(), "replace": { "widget.local.user.nope": "1" } })).await.unwrap_err();
        assert!(unknown.contains("widget.local.user.nope"), "{unknown}");
    });
}

#[test]
fn long_differences_are_cut_and_say_how_many_lines_were_left_out() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("long", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        let many = |lines: usize| "x\n".repeat(lines);
        for file in 0..12 {
            write(&room.library().join(CLOCK).join(format!("assets/keyboard/{file:02}.txt")), many(299));
        }
        write(&room.library().join(CLOCK).join("assets/keyboard/large.txt"), "x".repeat(256 * 1024 + 1));
        let answer = import(ai, &room).await;
        let files = answer["items"][0]["files"].as_array().unwrap();
        let shown = |at: usize| files[at]["lines"].as_str().unwrap().lines().count();
        assert_eq!((shown(0), &files[0]["lines_left_out"]), (200, &json!(100)), "one line says where the 299 are");
        assert_eq!((0..12).map(shown).sum::<usize>(), 2000);
        assert_eq!((shown(11), &files[11]["lines_left_out"]), (0, &json!(300)));
        assert_eq!(files[12], json!({ "name": "assets/keyboard/large.txt", "change": "added" }));
    });
}

#[test]
#[cfg(windows)]
fn a_file_in_use_stops_the_whole_import() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("in-use", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        ai.call("make", json!({ "folder": room.project(), "kind": "widget", "title": "Alarm" })).await.unwrap();
        add_line(&room.project(), "-- by the AI");
        add_layer(&room.project(), "music", &music("Louder"));
        let before = bytes_of(&room.library());
        let open = fs::File::open(room.library().join(CLOCK).join(PICTURE)).unwrap();
        let refused = ai.call("import", json!({ "folder": room.project() })).await.unwrap_err();
        assert!(refused.contains(CLOCK) && refused.contains("in use") && refused.contains("the library isn't changed"), "{refused}");
        assert!(before == bytes_of(&room.library()));
        assert!(room.app.changed.0.lock().unwrap().is_empty());
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(open);
        });
        assert_eq!(import(ai, &room).await["replaced"], json!(["layer.local.user.music", CLOCK]), "it waits for a file that is let go");
        closing.join().unwrap();
    });
}

#[test]
fn what_an_import_replaces_is_in_the_recycle_bin() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("bin", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.project(), "-- by the AI");
        add_layer(&room.project(), "music", &music("Louder"));
        import(ai, &room).await;
        let mut names: Vec<_> = binned(&room).iter().map(|item| item.name.to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["layer.local.user.music", CLOCK]);
        assert!(!room.library().with_file_name("importing").exists());
    });
}

#[test]
fn an_import_doesnt_change_what_is_on_the_keyboard() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("keyboard", native);
    let data = room.library().parent().unwrap().to_owned();
    for applied in ["theme.json", "key-layers.json", "glassdeckd/active/widget.deck"] {
        write(&data.join(applied), "as applied");
    }
    let applied = || {
        let mut files = files_of(&data);
        files.retain(|path, _| !path.starts_with(room.library()) && !path.starts_with(data.join("app")));
        files
    };
    let before = applied();
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.project(), "-- by the AI");
        assert_eq!(import(ai, &room).await["replaced"], json!([CLOCK]));
    });
    assert!(before == applied(), "an import only writes the library and its record");
}

#[test]
fn an_ai_program_is_told_which_tools_change_files() {
    let room = Room::new("annotations");
    with_ai(&room, async |ai| {
        let tools = ai.ask("tools/list", json!({})).await;
        for tool in tools["result"]["tools"].as_array().unwrap() {
            let writes = matches!(tool["name"].as_str().unwrap(), "make" | "copy" | "import" | "ask_to_apply");
            assert_eq!(tool["annotations"]["readOnlyHint"], !writes, "{tool:#}");
            let runs_scripts = matches!(tool["name"].as_str().unwrap(), "picture" | "keyboard_picture" | "run" | "test_controller");
            assert_eq!(tool["annotations"]["openWorldHint"], runs_scripts, "{tool:#}");
            let replaces = matches!(tool["name"].as_str().unwrap(), "import" | "ask_to_apply");
            assert_eq!(tool["annotations"]["destructiveHint"], replaces, "only these replace what is there: {tool:#}");
        }
    });
}

#[test]
fn the_guide_explains_every_tool_and_what_happens_to_your_changes() {
    let guide = fs::read_to_string(Path::new(REPO).join("docs/guides/ai.md")).unwrap();
    for tool in glassdeck_mcp::tools() {
        assert!(guide.contains(&format!("| `{}` |", tool.name)), "no {}", tool.name);
    }
    for told in ["Recycle Bin", "Apply", "If you changed", "If you deleted"] {
        assert!(guide.contains(told), "nothing on {told}");
    }
}

#[test]
fn an_import_that_glassdeck_stopped_in_is_undone_at_the_next_start() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("stopped", native);
    let data = glassdeck_paths::DataFolder::around(&room.library());
    let (importing, before) = (data.importing(), bytes_of(&room.library()));
    let (new, old) = (importing.join("new"), importing.join("old"));
    let renames = [
        (room.library().join(CLOCK), old.join(CLOCK)),
        (new.join("clock"), room.library().join(CLOCK)),
        (new.join("tides"), room.library().join("widget.local.user.tides")),
    ];
    let moves = json!({ "format": 1, "moves": [
        { "id": CLOCK, "new": renames[1].0, "place": renames[1].1, "old": renames[0].1 },
        { "id": "widget.local.user.tides", "new": renames[2].0, "place": renames[2].1, "old": old.join("widget.local.user.tides") },
    ] });
    for stopped_after in 0..=renames.len() {
        write(&new.join("clock/keyboard.luau"), "-- new");
        write(&new.join("tides/keyboard.luau"), "-- new");
        fs::create_dir_all(&old).unwrap();
        write(&importing.join("moves.json"), moves.to_string());
        for (from, to) in &renames[..stopped_after] {
            fs::rename(from, to).unwrap();
        }
        recover(&data).unwrap();
        assert!(bytes_of(&room.library()) == before, "stopped after {stopped_after} renames");
        assert!(!importing.exists());
    }
    write(&new.join("clock/keyboard.luau"), "-- only copied so far");
    recover(&data).unwrap();
    assert!(bytes_of(&room.library()) == before && !importing.exists());
    write(&new.join("clock/keyboard.luau"), "-- undone, and stopped again before the Recycle Bin");
    write(&importing.join("undone.json"), moves.to_string());
    recover(&data).unwrap();
    assert!(bytes_of(&room.library()) == before && !importing.exists());
    empty_bin_of(&room);
}

type Change<'a> = Box<dyn Fn() + Send + Sync + 'a>;

/// An app where something else changes the library after the import has compared it.
struct ChangedInBetween<F>(F);

impl<F: Fn() + Send + Sync> RunningApp for ChangedInBetween<F> {
    fn check_idle(&self, _: &QualifiedId) -> anyhow::Result<()> {
        (self.0)();
        Ok(())
    }

    fn library_changed(&self, _: &[QualifiedId]) {}

    fn applied(&self) -> anyhow::Result<AppliedSetup> {
        unreachable!("an import doesn't ask what the keyboard shows")
    }

    fn script_log(&self) -> anyhow::Result<glassdeck_api::ScriptLog> {
        unreachable!("an import doesn't read the log")
    }

    fn check_can_apply(&self) -> anyhow::Result<()> {
        unreachable!("an import applies nothing")
    }

    fn keyboard_link(&self) -> anyhow::Result<glassdeck_api::KeyboardLink> {
        unreachable!("an import applies nothing")
    }

    fn build(&self, _: &glassdeck_api::Theme, _: &std::collections::BTreeSet<String>) -> anyhow::Result<()> {
        unreachable!("an import builds nothing for the keyboard")
    }

    fn open_question(&self) -> &OpenQuestion {
        unreachable!("an import asks the user nothing")
    }

    fn show_question(&self, _: &ApplyQuestion) {
        unreachable!("an import asks the user nothing")
    }
}

#[test]
fn a_change_while_an_import_runs_stops_it() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("in-between", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.project(), "-- by the AI");
        ai.call("make", json!({ "folder": room.project(), "kind": "widget", "title": "Tides" })).await.unwrap();
    });
    let (clock, tides) = (room.library().join(CLOCK), room.library().join("widget.local.user.tides"));
    let new_picture = clock.join("assets/keyboard/new.png");
    let changes: [(&str, Change); 2] = [
        ("a new picture", Box::new(|| write(&new_picture, DOT))),
        ("a new widget with the same id", Box::new(|| write(&tides.join("keyboard.luau"), "-- the user's own"))),
    ];
    for (what, change) in changes {
        let before = bytes_of(&room.library());
        let stopped = projects::import(text(&room.project()), &BTreeMap::new(), &room.folders(), &ChangedInBetween(&change)).unwrap_err();
        assert!(format!("{stopped:#}").contains("changed while"), "{what}: {stopped:#}");
        let mut kept = bytes_of(&room.library());
        kept.retain(|path, _| !before.contains_key(path));
        assert_eq!(kept.len(), 1, "{what} is kept, and nothing of the AI's is in: {:?}", kept.keys());
        fs::remove_file(room.library().join(kept.keys().next().unwrap())).unwrap();
        let _ = fs::remove_dir(&tides);
    }
    empty_bin_of(&room);
}

#[test]
fn a_file_whose_name_starts_with_a_dot_is_copied_compared_and_imported() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("dot-files", native);
    let glow = Path::new(CLOCK).join("assets/keyboard/.glow.png");
    write(&room.library().join(&glow), DOT);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        assert!(room.project().join(&glow).is_file());
        write(&room.library().join(&glow), "changed by the user");
        add_line(&room.project(), "-- by the AI");
        let stopped = import(ai, &room).await;
        assert_eq!(stopped["items"][0]["files"][0]["name"], "assets/keyboard/.glow.png", "{stopped:#}");
        import_over(ai, &room, &stopped["items"][0]["revision"]).await;
        assert_eq!(fs::read(room.library().join(&glow)).unwrap(), DOT);
    });
}

#[test]
fn an_import_never_replaces_the_users_own_git_repository() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("git", native);
    write(&room.library().join(CLOCK).join(".git/config"), "the user's own");
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        add_line(&room.project(), "-- by the AI");
        let before = bytes_of(&room.library());
        let refused = ai.call("import", json!({ "folder": room.project() })).await.unwrap_err();
        assert!(refused.contains("Git repository") && refused.contains(CLOCK), "{refused}");
        assert!(before == bytes_of(&room.library()));
    });
}

#[test]
fn a_folder_that_starts_with_a_dot_is_never_a_package() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("dot-folder", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        copy(&room.project().join(CLOCK), &room.project().join(".old"));
        assert_eq!(ai.check(text(&room.project())).await["problems"], json!([]));
        assert_eq!(import(ai, &room).await["same"], json!([MEDIA, "layer.local.user.music", CLOCK]));
    });
}

#[test]
fn a_package_folder_with_nothing_in_it_stops_an_import_as_it_fails_check() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("empty-package", native);
    with_ai(&room, async |ai| {
        copy_all(ai, &room).await;
        fs::create_dir(room.project().join("widget.local.user.empty")).unwrap();
        let answer = import(ai, &room).await;
        assert_eq!(answer["result"], "mistakes", "{answer:#}");
        assert_eq!(answer["problems"], ai.check(text(&room.project())).await["problems"]);
    });
}

#[test]
fn edits_made_before_a_late_undo_are_in_the_recycle_bin() {
    let room = stocked("late-undo", PathBuf::new());
    let data = glassdeck_paths::DataFolder::around(&room.library());
    let (new, old) = (data.importing().join("new").join(CLOCK), data.importing().join("old").join(CLOCK));
    let place = room.library().join(CLOCK);
    let before = bytes_of(&room.library());
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::rename(&place, &old).unwrap();
    write(&place.join("keyboard.luau"), "-- imported, then edited by the user");
    let moves = json!({ "format": 1, "moves": [{ "id": CLOCK, "new": new, "place": place, "old": old }] });
    write(&data.importing().join("moves.json"), moves.to_string());

    recover(&data).unwrap();
    assert!(bytes_of(&room.library()) == before && !data.importing().exists());
    let edited = binned(&room);
    assert_eq!(edited.iter().map(|item| item.name.to_string_lossy()).collect::<Vec<_>>(), [CLOCK]);
    empty_bin_of(&room);
}

#[test]
fn a_package_named_by_its_own_folder_is_imported_whatever_the_folder_is_called() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("dot-named", native);
    with_ai(&room, async |ai| {
        let folder = room.folder.join(".tides");
        ai.call("make", json!({ "folder": room.project(), "kind": "widget", "title": "Tides" })).await.unwrap();
        fs::rename(room.project().join("widget.local.user.tides"), &folder).unwrap();
        let import = json!({ "folder": folder });
        assert_eq!(ai.call("import", import.clone()).await.unwrap()["added"], json!(["widget.local.user.tides"]));
        write(&folder.join("keyboard.luau"), "local wrong: number = \"text\"");
        assert_eq!(ai.call("import", import).await.unwrap()["result"], "mistakes");
    });
}

/// Two sub-layers, of which the lower one is on by default.
fn games() -> Value {
    let media = |id: &str| json!({ "set": MEDIA, "id": id, "type": "action" });
    let sub_layers = json!([
        { "name": "combat", "type": "fixed", "on_by_default": false, "slots": { "F7": media("next") } },
        { "name": "flight", "type": "fixed", "on_by_default": true, "slots": { "F7": media("play"), "F8": media("mute") } }
    ]);
    layer_with("Games", &json!({ MEDIA: { "options": {} } }), &sub_layers)
}

#[test]
fn an_ai_works_on_a_layer_with_the_same_tools_as_any_package() {
    const GAMES: &str = "layer.local.user.games";
    let Some(native) = native_for_tests() else { return };
    let room = stocked("layer-tools", native);
    add_layer(&room.library(), "games", &games());
    apply(&room, json!({ "format": 1, "background": { "package": glassdeck_proto::BUILT_IN_BACKGROUND }, "stacks": { "base": [{ "layer": "layer.local.user.music" }] } }));
    *room.app.link.lock().unwrap() = Some(KeyboardLink::Connected);
    with_ai(&room, async |ai| {
        let listed = ai.call("list", json!({})).await.unwrap();
        assert!(listed["items"].as_array().unwrap().contains(&json!({ "id": GAMES, "type": "layer", "title": "Games", "version": "1.0.0" })), "{listed:#}");
        let read = ai.call("read", json!({ "id": GAMES })).await.unwrap();
        let manifest: Value = serde_json::from_str(read["files"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(manifest["details"], games()["details"]);

        ai.call("make", json!({ "folder": room.project(), "kind": "layer", "title": "Desk" })).await.unwrap();
        ai.call("copy", json!({ "folder": room.project(), "ids": [GAMES] })).await.unwrap();
        let mut changed = games();
        changed["details"]["sub_layers"][0]["on_by_default"] = json!(true);
        add_layer(&room.project(), "games", &changed);
        assert_eq!(ai.check(text(&room.project())).await["problems"], json!([]));
        assert_same(&import(ai, &room).await, &json!({ "result": "imported", "added": ["layer.local.user.desk"], "replaced": [GAMES], "same": [] }));

        let _ = tokio::time::timeout(Duration::from_secs(5), ai.call("ask_to_apply", json!({ "layers": [{ "id": GAMES, "controlled": false }] }))).await;
        let shown = room.app.shown.lock().unwrap().clone();
        assert_eq!(serde_json::to_value(&shown[0].change).unwrap()["sections"][0]["rows"][0]["name"], "Games", "{shown:#?}");
    });
}

#[test]
fn a_layer_file_of_the_old_format_is_refused_with_what_to_do() {
    let Some(native) = native_for_tests() else { return };
    let room = stocked("old-layer", native);
    write(&room.project().join("layers/desk.layer.json"), json!({ "name": "Desk", "sets": {}, "slots": {} }).to_string());
    with_ai(&room, async |ai| {
        let before = files_of(&room.library());
        let checked = ai.check(text(&room.project())).await;
        let problem = &checked["problems"][0];
        for part in ["a layer is a package now", "`make` with kind \"layer\"", "manifest.json"] {
            assert!(problem["message"].as_str().unwrap().contains(part), "{checked:#}");
        }
        let imported = import(ai, &room).await;
        assert_eq!((&imported["result"], &imported["problems"]), (&json!("mistakes"), &checked["problems"]));
        assert!(before == files_of(&room.library()));
    });
}
