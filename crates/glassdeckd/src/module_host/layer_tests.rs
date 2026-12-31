//! Layers' host halves, against the keyboard's side of the Link.

use std::fs;
use std::path::Path;
use std::time::Duration;

use glassdeck_key_layers::doc::SentLayer;
use glassdeck_package::Kind;
use glassdeck_proto::Message;

use super::tests::{host, logged};
use super::*;

const GAME: &str = "layer.local.user.game";
const MUSIC: &str = "layer.local.user.music";
const BRIDGE: &str = "export type mode = KeyboardState<string>";
const SENDS: &str = "keyboard.bridge.mode('at start')\nscript.every(1, function() keyboard.bridge.mode('later') end)";

/// glassdeckd's module host with these layers applied, by their name and `host.luau`
struct Applied {
    host: Host,
    folder: PathBuf,
}

impl Drop for Applied {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Applied {
    fn new(name: &str, layers: &[(&str, &str)]) -> Self {
        let (host, folder) = host(&format!("layers-{name}"), &[]);
        let mut applied = Self { host, folder };
        for (layer, script) in layers {
            applied.apply(layer, script);
        }
        applied.host.uplink.connect_for_test();
        applied.handle(HostCommand::Keyboard(true));
        applied.host.uplink.take_waiting();
        applied
    }

    fn apply(&mut self, name: &str, script: &str) {
        let package = pack(&self.folder, name, script);
        let Kind::Layer(details) = &package.manifest().kind else { panic!("a layer") };
        let sent = SentLayer { title: name.into(), details: details.clone(), scripted: true };
        self.host.theme.key_layers.layers.insert(package.id().to_string(), sent);
    }

    fn handle(&mut self, command: HostCommand) {
        self.host.handle(command);
        self.host.flush();
    }

    /// The keyboard says that these layers run, each with its run.
    fn running(&mut self, running: &[(&str, u32)]) {
        self.handle(HostCommand::Layers(running.iter().map(|&(layer, run)| RunningLayer { layer: layer.into(), run }).collect()));
    }

    fn wait(&mut self, seconds: u64) {
        let now = Instant::now() + Duration::from_secs(seconds);
        self.host.run_each(now, |side| side.run_timers(now));
        self.host.flush();
    }

    /// What was sent to the layers' scripts since the last time: the run, and the text in it
    fn sent(&self) -> Vec<(u32, String)> {
        let to_layer = |message| match message {
            Message::ScriptMessage { to: ScriptTarget::Layer(run), payload, .. } => Some((run, String::from_utf8_lossy(&payload).chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect())),
            _ => None,
        };
        self.host.uplink.take_waiting().into_iter().filter_map(to_layer).collect()
    }
}

fn pack(folder: &Path, name: &str, script: &str) -> Deck {
    let source = folder.join(name);
    fs::create_dir_all(&source).unwrap();
    let manifest = format!(r#"{{ "format": 1, "api": "0.3.0", "id": "local.user.{name}", "title": "{name}", "version": "1.0.0", "type": "layer", "details": {{ "format": 1, "sub_layers": [{{ "name": "keys", "type": "dynamic", "on_by_default": true }}] }} }}"#);
    for (file, text) in [("manifest.json", manifest.as_str()), ("config.luau", "action('label', 'Label')"), ("keyboard.luau", ""), ("host.luau", script), ("bridge.luau", BRIDGE)] {
        fs::write(source.join(file), text).unwrap();
    }
    glassdeck_package::pack_folder(&source, &folder.join("packages").join(format!("layer.local.user.{name}.deck"))).unwrap()
}

#[test]
fn a_layers_host_luau_starts_and_stops_with_its_layer() {
    let mut applied = Applied::new("starts", &[("game", SENDS)]);
    applied.wait(2);
    assert_eq!(applied.sent(), [], "its layer isn't on");
    applied.running(&[(GAME, 7)]);
    assert_eq!(applied.sent().len(), 1);
    applied.running(&[(GAME, 7)]);
    assert_eq!(applied.sent(), [], "the same run doesn't start again");
    applied.wait(2);
    assert_eq!(applied.sent().len(), 1, "it goes on while the layer is on");
    applied.running(&[]);
    applied.wait(9);
    assert_eq!(applied.sent(), []);
    applied.running(&[(GAME, 8)]);
    assert!(matches!(&applied.sent()[..], [(8, text)] if text.contains("at start")), "it starts from the top");
}

#[test]
fn each_layers_host_luau_sends_to_its_own_layer_and_what_an_ended_run_sent_isnt_sent() {
    let mut applied = Applied::new("own-layer", &[("game", "keyboard.bridge.mode('game')"), ("music", "keyboard.bridge.mode('music')")]);
    applied.running(&[(GAME, 1), (MUSIC, 2)]);
    let sent = applied.sent();
    assert!(matches!(&sent[..], [(1, game), (2, music)] if game.contains("game") && music.contains("music")), "{sent:?}");

    applied.running(&[(GAME, 3), (MUSIC, 2)]);
    applied.running(&[(MUSIC, 2)]);
    assert_eq!(applied.sent(), [], "Game went off before it was sent");
}

#[test]
fn after_a_reconnect_only_the_layers_that_are_on_have_their_host_luau() {
    let mut applied = Applied::new("reconnect", &[("game", SENDS), ("music", SENDS)]);
    applied.running(&[(GAME, 1), (MUSIC, 2)]);
    applied.handle(HostCommand::Keyboard(false));
    applied.sent();
    applied.wait(2);
    assert_eq!(applied.sent(), [], "none runs without the keyboard");

    applied.handle(HostCommand::Keyboard(true));
    applied.wait(2);
    assert_eq!(applied.sent(), [], "none runs until the keyboard says which layers are on");
    applied.running(&[(GAME, 1)]);
    applied.wait(2);
    assert!(matches!(applied.sent()[..], [(1, _)]), "Game's starts again, and Music's doesn't");

    let mut restarted = Applied::new("restarted", &[("game", SENDS), ("music", SENDS)]);
    restarted.running(&[(GAME, 1)]);
    assert!(matches!(restarted.sent()[..], [(1, _)]), "a new glassdeckd starts the one that is on");
}

#[test]
fn a_failing_host_luau_tells_the_keyboard_and_the_log_and_isnt_tried_again() {
    for (name, script, waits) in [("fails-at-once", "error('no')", 0), ("fails-later", "script.every(1, function() error('no') end)", 2)] {
        let mut applied = Applied::new(name, &[("game", script)]);
        applied.running(&[(GAME, 5)]);
        applied.wait(waits);
        let told = applied.host.uplink.take_waiting();
        assert!(matches!(&told[..], [Message::LayerFailed { run: 5, error }] if error.as_str().contains("no")), "{told:?}");
        let log = logged(&applied.host);
        assert!(matches!(&log[..], [(from, _, ScriptOutput::Error, text)] if from == GAME && text.contains("no")), "{log:?}");
        applied.wait(20);
        applied.running(&[(GAME, 5)]);
        assert_eq!((applied.host.uplink.take_waiting(), logged(&applied.host).len()), (vec![], 1));
    }
}

#[test]
fn what_a_new_version_logs_before_the_whole_setup_is_applied_stays() {
    let mut applied = Applied::new("new-version", &[("game", "print('old')")]);
    applied.handle(HostCommand::Theme(applied.host.theme.clone()));
    applied.running(&[(GAME, 1)]);
    let texts = |applied: &Applied| logged(&applied.host).into_iter().map(|(_, _, _, text)| text).collect::<Vec<_>>();
    assert_eq!(texts(&applied), ["old"]);
    applied.running(&[(GAME, 2)]);
    assert_eq!(texts(&applied), ["old", "old"], "the same version started again");

    thread::sleep(Duration::from_millis(20));
    applied.apply("game", "print('new') error('no')");
    applied.running(&[(GAME, 3)]);
    applied.handle(HostCommand::Theme(applied.host.theme.clone()));
    let now = texts(&applied);
    assert!(matches!(&now[..], [new, error] if new == "new" && error.contains("no")), "{now:?}");
}

#[test]
fn what_the_old_version_logs_until_the_new_one_starts_goes() {
    let mut applied = Applied::new("old-version", &[("game", "script.every(1, function() print('old') end)")]);
    applied.handle(HostCommand::Theme(applied.host.theme.clone()));
    applied.running(&[(GAME, 1)]);
    thread::sleep(Duration::from_millis(20));
    applied.apply("game", "print('new')");
    applied.handle(HostCommand::Theme(applied.host.theme.clone()));
    applied.wait(2);
    let texts = |applied: &Applied| logged(&applied.host).into_iter().map(|(_, _, _, text)| text).collect::<Vec<_>>();
    assert_eq!(texts(&applied), ["old"], "the keyboard still has the old one");
    applied.running(&[(GAME, 2)]);
    assert_eq!(texts(&applied), ["new"]);
}

#[test]
fn a_failed_request_isnt_a_failed_layer() {
    let mut applied = Applied::new("request", &[("game", "script.every(1, function() print('ok', net.get('http://127.0.0.1:9').ok) end)")]);
    applied.running(&[(GAME, 5)]);
    applied.wait(1);
    let give_up = Instant::now() + Duration::from_secs(20);
    let answered = |applied: &Applied| logged(&applied.host).iter().any(|(_, _, kind, text)| *kind == ScriptOutput::Print && text == "ok\tfalse");
    while !answered(&applied) && Instant::now() < give_up {
        thread::sleep(Duration::from_millis(10));
        applied.handle(HostCommand::Answered);
    }
    assert!(answered(&applied), "{:?}", logged(&applied.host));
    assert_eq!(applied.host.uplink.take_waiting(), []);
}

#[test]
fn a_layers_host_luau_has_no_live_resources() {
    let mut applied = Applied::new("live", &[("game", "live.clear('cover')")]);
    applied.running(&[(GAME, 5)]);
    assert!(matches!(&applied.host.uplink.take_waiting()[..], [Message::LayerFailed { run: 5, .. }]));
}

#[test]
fn a_layer_that_isnt_applied_or_has_an_empty_host_luau_has_no_host_side() {
    let mut applied = Applied::new("not-applied", &[("game", "-- nothing yet\n")]);
    pack(&applied.folder, "music", SENDS);
    applied.running(&[(GAME, 1), (MUSIC, 2)]);
    applied.wait(2);
    assert_eq!(applied.host.uplink.take_waiting(), []);

    applied.apply("music", SENDS);
    applied.handle(HostCommand::Theme(applied.host.theme.clone()));
    assert!(matches!(applied.sent()[..], [(2, _)]), "it starts once the setup with it is applied");
}
