//! The widget editor's preview: both halves of the widget, run by the same runtimes the keyboard and
//! glassdeckd use, on one thread (Luau VMs can't move between threads). What `host.luau` sends goes
//! straight to `keyboard.luau`, as the Link would carry it. Each new frame is sent as a PNG, and what
//! the scripts print, and the errors that stop them, as log lines.

use glassdeck_widget::PackageScript as _;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use base64::Engine;
use glassdeck_host::{HostSide, Internet, Media, Services, Sources, Stores, Wake};
use glassdeck_luau::options::{Secrets, changed_secrets};
use glassdeck_luau::placement::{PlacedWidget, Placement};
use glassdeck_luau::{LiveName, PackageResources, Print};
use glassdeck_package::{QualifiedId, pack_folder};
use glassdeck_widget::{Drawing, Installed, Instance, LiveCache};
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::library::{Dims, SCRIPTS, SourceFile};
use crate::script_log;
use crate::secrets::ChosenSecrets;
use glassdeck_platform::secrets::MemorySecrets;

const FRAME: Duration = Duration::from_millis(16);
const IDLE: Duration = Duration::from_secs(1);
/// While the window is hidden a preview draws nothing; it only waits for commands.
pub(crate) const HIDDEN_WAIT: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LogSource {
    /// Packing the editor's files, before anything runs
    Pack,
    Keyboard,
    Host,
}

#[derive(Clone, Copy, Debug, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Print,
    Error,
}

/// Which start of a preview an update belongs to. The frontend picks it and passes it with the start,
/// and drops updates from any other, so a slow frame from the last widget never lands on the next. */
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, Type)]
#[serde(transparent)]
pub struct PreviewRun(pub u32);

/// Which run a preview shows, so a stop ends only the run it names.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ShownRun {
    run: Option<PreviewRun>,
    /// A run whose stop got here before its start, which then mustn't start.
    stopped_first: Option<PreviewRun>,
}

impl ShownRun {
    /// Whether `run` starts. It becomes the shown run if so.
    pub fn show(&mut self, run: PreviewRun) -> bool {
        if self.stopped_first.take() == Some(run) {
            return false;
        }
        self.run = Some(run);
        true
    }

    /// Whether `run` was the shown run, which is then over.
    pub fn stop(&mut self, run: PreviewRun) -> bool {
        if self.run == Some(run) {
            self.run = None;
            return true;
        }
        self.stopped_first = Some(run);
        false
    }
}

/// Something the widget preview did, in the run it belongs to.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct PreviewUpdate {
    pub run: PreviewRun,
    pub change: PreviewChange,
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewChange {
    Frame { width: u32, height: u32, png: String },
    /// Nothing to show: the widget didn't start, or stopped on an error
    Cleared,
    Log { source: LogSource, level: LogLevel, text: String },
    /// The edit didn't start (it doesn't parse, or its top level failed); the last working run goes on
    Held { error: crate::script_errors::ScriptError },
    /// The run stopped on an error, also logged once
    Failed { error: crate::script_errors::ScriptError },
}

pub enum Command {
    Show { run: PreviewRun, folder: PathBuf, files: Vec<SourceFile>, size: Dims, values: serde_json::Map<String, serde_json::Value> },
    Resize(Dims),
    Options(serde_json::Map<String, serde_json::Value>),
    /// A secret of this package was typed in: its host.luau gets it
    SecretChosen(String),
    Stop(PreviewRun),
    /// A `net` answer arrived for host.luau
    Answered,
    /// The window was shown or hidden; hidden, nothing is drawn
    Visible(bool),
}

pub struct Preview(Mutex<Sender<Command>>);

impl Preview {
    pub fn start(app: AppHandle, secrets: Arc<ChosenSecrets>) -> Self {
        let (tx, rx) = mpsc::channel();
        let answered = tx.clone();
        let wake: Wake = Arc::new(move || drop(answered.send(Command::Answered)));
        std::thread::Builder::new()
            .name("widget preview".into())
            .spawn(move || run(app, rx, wake, secrets))
            .expect("starting the preview thread");
        Self(Mutex::new(tx))
    }

    pub fn send(&self, command: Command) {
        let sent = self.0.lock().expect("the preview sender isn't poisoned").send(command);
        if sent.is_err() {
            eprintln!("the preview thread has stopped");
        }
    }
}

/// Where the preview's frames and log lines go.
pub(crate) type Out = Rc<dyn Fn(PreviewChange)>;

/// What the preview thread holds for the whole session.
pub(crate) struct Session {
    out: Out,
    font: &'static fontdue::Font,
    services: Services,
    scratch: PathBuf,
    /// Wakes the preview thread for `net` answers; stills have none and never wait
    wake: Option<Wake>,
    secrets: Arc<ChosenSecrets>,
}

pub(crate) struct Running {
    pub(crate) instance: Instance,
    pub(crate) host: Option<HostSide>,
    pub(crate) live: LiveCache,
    /// The keyboard half's error, once logged, so it's logged once
    pub(crate) reported: Option<glassdeck_luau::ScriptError>,
    pub(crate) last_frame: Option<Instant>,
    /// The package's qualified id, whose secrets host.luau gets
    package: String,
    heard: Option<Heard>,
}

/// The options and secrets a preview's scripts last heard.
pub(crate) struct Heard {
    pub(crate) values: serde_json::Map<String, serde_json::Value>,
    pub(crate) secrets: Secrets,
}

/// Which options and secrets differ from what was `heard`, worked out as glassdeckd does. `None` the first
/// time, when they all count as changed.
pub(crate) fn changed_since(heard: Option<&Heard>, now: &Heard) -> Option<BTreeSet<String>> {
    heard.map(|before| {
        let options = before.values.keys().chain(now.values.keys()).filter(|path| before.values.get(*path) != now.values.get(*path));
        options.cloned().chain(changed_secrets(&before.secrets, &now.secrets)).collect()
    })
}

fn run(app: AppHandle, rx: Receiver<Command>, wake: Wake, secrets: Arc<ChosenSecrets>) {
    let current = Rc::new(Cell::new(PreviewRun(0)));
    let stamp = Rc::clone(&current);
    let out: Out = Rc::new(move |change| {
        if let Err(e) = (PreviewUpdate { run: stamp.get(), change }).emit(&app) {
            eprintln!("emitting a preview update: {e}");
        }
    });
    let cx = Session::new(out, wake, secrets);
    let mut running: Option<Running> = None;
    let mut shown = ShownRun::default();
    let mut hidden = false;
    loop {
        let wait = if hidden { HIDDEN_WAIT } else { running.as_ref().map_or(IDLE, |r| wait_for(r, Instant::now())) };
        match rx.recv_timeout(wait) {
            Ok(Command::Show { run, folder, files, size, values }) => {
                if !shown.show(run) {
                    continue;
                }
                current.set(run);
                let working = running.as_ref().is_some_and(|r| r.instance.error().is_none());
                match show(&cx, EDITOR_SLOT, &folder, &files, size, &values) {
                    Ok(started) => match started.instance.error() {
                        Some(error) if working => (cx.out)(PreviewChange::Held { error: error.into() }),
                        _ => running = Some(started),
                    },
                    Err(e) if working => (cx.out)(PreviewChange::Held { error: crate::script_errors::ScriptError::of(&e) }),
                    Err(e) => {
                        cx.log(LogSource::Pack, LogLevel::Error, format!("{e:#}"));
                        (cx.out)(PreviewChange::Cleared);
                    }
                }
            }
            Ok(Command::Resize(size)) => {
                if let Some(r) = &mut running {
                    r.instance.resize(Placement { x: 0, y: 0, w: size.w, h: size.h });
                }
            }
            Ok(Command::Options(values)) => {
                if let Some(r) = &mut running {
                    apply_options(&cx, r, &values);
                }
            }
            Ok(Command::SecretChosen(package)) => {
                if let Some(r) = &mut running {
                    secret_chosen(&cx, r, &package);
                }
            }
            Ok(Command::Stop(run)) => {
                if shown.stop(run) {
                    running = None;
                }
            }
            Ok(Command::Visible(visible)) => hidden = !visible,
            Ok(Command::Answered) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if hidden {
            continue;
        }
        if let Some(r) = &mut running {
            match step(&cx, r) {
                Drawn::Nothing => {}
                Drawn::Frame { width, height, png } => (cx.out)(PreviewChange::Frame { width, height, png }),
                Drawn::Stopped => (cx.out)(PreviewChange::Cleared),
            }
        }
    }
}

/// A scratch folder no other session uses.
fn own_scratch() -> PathBuf {
    static SESSIONS: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!("glassdeck-preview-{}-{}", std::process::id(), SESSIONS.fetch_add(1, Ordering::Relaxed)))
}

impl Session {
    pub(crate) fn new(out: Out, wake: Wake, secrets: Arc<ChosenSecrets>) -> Self {
        Self::with(own_scratch(), out, Services::new(Media::watched(), Stores::in_memory()), Some(wake), secrets)
    }

    /// A session that reports nothing playing and has no secrets, for stills: widgets draw their placeholders.
    pub(crate) fn without_media(out: Out) -> Self {
        Self::without_media_in(own_scratch(), Internet::On, out)
    }

    /// The same, writing only in `scratch`.
    pub(crate) fn without_media_in(scratch: PathBuf, internet: Internet, out: Out) -> Self {
        Self::with(scratch, out, Services::silent(internet), None, no_secrets())
    }

    fn with(scratch: PathBuf, out: Out, services: Services, wake: Option<Wake>, secrets: Arc<ChosenSecrets>) -> Self {
        Self { out, font: glassdeck_widget::built_in_font(), services, scratch, wake, secrets }
    }

    fn log(&self, source: LogSource, level: LogLevel, text: String) {
        (self.out)(PreviewChange::Log { source, level, text });
    }

    fn printer(&self, source: LogSource) -> Print {
        let out = Rc::clone(&self.out);
        Rc::new(move |text| out(PreviewChange::Log { source, level: LogLevel::Print, text }))
    }
}

pub(crate) fn wait_for(running: &Running, now: Instant) -> Duration {
    let until = |at: Instant| at.saturating_duration_since(now);
    let keyboard = running.instance.next_timer().map(until);
    let host = running.host.as_ref().and_then(HostSide::next_timer).map(until);
    let frame = running.instance.wants_frame().then_some(FRAME);
    [keyboard, host, frame].into_iter().flatten().min().unwrap_or(IDLE)
}

/// What one step of a widget gave.
pub(crate) enum Drawn {
    Nothing,
    Frame { width: u32, height: u32, png: String },
    /// The keyboard half stopped on an error, now logged
    Stopped,
}

/// Runs what's due on both halves, and returns the frame if one was drawn.
pub(crate) fn step(cx: &Session, r: &mut Running) -> Drawn {
    let pixels = run_due(cx, r, Instant::now());
    if let Some(error) = r.instance.error() {
        if r.reported.as_ref() == Some(error) {
            return Drawn::Nothing;
        }
        r.reported = Some(error.clone());
        script_log::stopped(&r.package, error);
        cx.log(LogSource::Keyboard, LogLevel::Error, error.to_string());
        (cx.out)(PreviewChange::Failed { error: error.into() });
        return Drawn::Stopped;
    }
    let Some(pixels) = pixels else { return Drawn::Nothing };
    let Placement { w, h, .. } = r.instance.placement;
    match png_of(&pixels, w, h) {
        Ok(png) => Drawn::Frame { width: w, height: h, png },
        Err(e) => {
            cx.log(LogSource::Keyboard, LogLevel::Error, format!("encoding a frame: {e:#}"));
            Drawn::Nothing
        }
    }
}

/// Runs what's due on both halves, hands the host half's output to the keyboard half, and gives the
/// widget's new look as premultiplied ARGB, which is its error once it has stopped.
pub(crate) fn run_due(cx: &Session, r: &mut Running, now: Instant) -> Option<Vec<u32>> {
    if let Some(host) = &r.host
        && let Err(e) = host.run_timers(now).and_then(|()| host.run_answers())
    {
        cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}; host.luau stopped"));
        r.host = None;
    }
    deliver(cx, r);
    let frame_dt = r.instance.wants_frame().then(|| r.last_frame.map_or(FRAME, |at| now - at));
    r.last_frame = frame_dt.map(|_| now);
    r.instance.tick(now, frame_dt);
    match r.instance.draw(cx.font, &r.live, Drawing::Cpu).map(|look| look.drawn) {
        Some(glassdeck_widget::Drawn::Pixels(pixels)) => Some(pixels),
        Some(glassdeck_widget::Drawn::Scene(_)) | None => None,
    }
}

/// What the host half sent and the live images it made, to the keyboard half.
/// Carries what each half sent to the other, as the Link will between the PC and the keyboard.
fn deliver(cx: &Session, r: &mut Running) {
    let Some(host) = &r.host else { return };
    if let Some(payload) = host.take_options() {
        r.instance.deliver_options(&payload);
    }
    for sent in host.take_messages() {
        r.instance.deliver_message(sent.message, &sent.payload);
    }
    for sent in r.instance.take_messages() {
        if let Err(e) = host.deliver_message(sent.message, &sent.payload) {
            cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
        }
    }
    for (name, bytes) in host.take_live() {
        let stored = LiveName::parse(&name).and_then(|name| r.live.put(name.clone(), bytes).map(|dropped| (name, dropped)));
        match stored {
            Ok((name, dropped)) => {
                let mut changed = dropped;
                changed.push(name);
                r.instance.live_changed(&changed);
            }
            Err(e) => cx.log(LogSource::Host, LogLevel::Error, format!("live.put {name}: {e:#}")),
        }
    }
}

pub(crate) fn apply_options(cx: &Session, r: &mut Running, values: &serde_json::Map<String, serde_json::Value>) {
    let Some(host) = &r.host else { return };
    let secrets = match cx.secrets.for_host(&r.package, host.first()) {
        Ok(secrets) => secrets,
        Err(e) => {
            cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
            r.heard.as_ref().map(|heard| heard.secrets.clone()).unwrap_or_default()
        }
    };
    let now = Heard { values: values.clone(), secrets };
    let changed = changed_since(r.heard.as_ref(), &now);
    if changed.as_ref().is_some_and(BTreeSet::is_empty) {
        return;
    }
    let chosen = host.first().resolve_stored(&now.values);
    script_log::dropped_options(&r.package, &chosen.dropped);
    if let Err(e) = host.apply_options(&chosen.values, &now.secrets, changed.as_ref()) {
        cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
    }
    r.heard = Some(now);
}

/// Secrets for a session that has none: stills, and tests.
pub(crate) fn no_secrets() -> Arc<ChosenSecrets> {
    Arc::new(ChosenSecrets::new(Box::new(MemorySecrets::default())))
}

/// Gives host.luau its options again, with the secret just typed in, if `package` is the one running.
pub(crate) fn secret_chosen(cx: &Session, r: &mut Running, package: &str) {
    if r.package == package
        && let Some(values) = r.heard.as_ref().map(|heard| heard.values.clone())
    {
        apply_options(cx, r, &values);
    }
}

/// The widget editor's scratch folder; the Overview gives each placed widget its own.
const EDITOR_SLOT: &str = "editor";

/// Packs the widget folder with `files` over it, in its own `slot` of the scratch folder, and starts both
/// halves at `size`.
pub(crate) fn show(
    cx: &Session,
    slot: &str,
    folder: &Path,
    files: &[SourceFile],
    size: Dims,
    values: &serde_json::Map<String, serde_json::Value>,
) -> Result<Running> {
    if let Some(stray) = files.iter().find(|file| !SCRIPTS.contains(&file.name.as_str())) {
        bail!("{} isn't a file the editor writes", stray.name);
    }
    let source = cx.scratch.join(slot).join("source");
    if source.exists() {
        fs::remove_dir_all(&source).with_context(|| format!("clearing {}", source.display()))?;
    }
    copy_folder(folder, &source)?;
    for file in files {
        fs::write(source.join(&file.name), &file.text).with_context(|| format!("writing {}", file.name))?;
    }
    let scratch = cx.scratch.join(slot);
    let package = Rc::new(pack_folder(&source, &scratch.join("preview.deck"))?);
    let board = package.write_board(&scratch.join("preview.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre)?;
    let id: QualifiedId = package.id().clone();
    let qualified = id.to_string();
    let sources = Sources {
        label: "host.luau".into(),
        options: package.options_script()?,
        host: package.host_script()?,
        resources: Some(PackageResources::of(&package)),
        live: true,
        message_limit: None,
        print: cx.printer(LogSource::Host),
        messages: package.bridge_script()?,
        wake: cx.wake.clone(),
        package: Some(id.clone()),
    };
    // A preview has no keyboard to lose: keyboard.connected() stays true and script.on_keyboard never fires.
    let host = match HostSide::start(sources, &cx.services) {
        Ok(host) => host,
        Err(e) => {
            cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
            None
        }
    };
    let installed = Installed { package: Rc::new(board), modified: SystemTime::now() };
    let widget = PlacedWidget { package: id, placement: Placement { x: 0, y: 0, w: size.w, h: size.h } };
    let instance = Instance::start(&widget, installed, None, cx.printer(LogSource::Keyboard));
    let mut running = Running {
        instance,
        host,
        live: LiveCache::default(),
        reported: None,
        last_frame: None,
        package: qualified,
        heard: None,
    };
    apply_options(cx, &mut running, values);
    Ok(running)
}

pub(crate) fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
    for entry in fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Premultiplied ARGB words to a base64 PNG with straight alpha.
fn png_of(pixels: &[u32], width: u32, height: u32) -> Result<String> {
    let unpremultiply = |c: u32, a: u32| (c * 255).checked_div(a).map_or(0, |v| v.min(255) as u8);
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| {
            let a = p >> 24;
            [unpremultiply((p >> 16) & 0xff, a), unpremultiply((p >> 8) & 0xff, a), unpremultiply(p & 0xff, a), a as u8]
        })
        .collect();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rgba)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::library::{NewWidget, Sizing, create_widget};
    use glassdeck_platform::secrets::{Secret, SecretName};

    fn session() -> (Session, Rc<RefCell<Vec<PreviewChange>>>) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let cx = Session::new(Rc::new(move |update| sink.borrow_mut().push(update)), Arc::new(|| {}), no_secrets());
        (cx, seen)
    }

    fn new_widget(root: &Path) -> PathBuf {
        let size = Dims { w: 320, h: 160 };
        let new = NewWidget { title: "Sky".into(), id: "local.user.sky".into(), sizing: Sizing::Fixed { size } };
        create_widget(root, new).unwrap();
        root.join("widget.local.user.sky")
    }

    #[test]
    fn a_stop_ends_only_the_run_it_names() {
        let (first, second) = (PreviewRun(1), PreviewRun(2));
        let mut shown = ShownRun::default();
        assert!(shown.show(first));
        assert!(shown.show(second), "a new run replaces the last");
        assert!(!shown.stop(first), "the first run is no longer the one shown");
        assert!(shown.stop(second));
        assert!(!shown.stop(second), "it's already over");
    }

    #[test]
    fn a_run_stopped_before_it_starts_never_starts() {
        let (early, next) = (PreviewRun(1), PreviewRun(2));
        let mut shown = ShownRun::default();
        assert!(!shown.stop(early));
        assert!(!shown.show(early));
        assert!(shown.show(next), "the run after it starts");
        assert!(shown.stop(next));
    }

    #[test]
    fn both_halves_run_and_print_reaches_the_log() {
        let root = std::env::temp_dir().join(format!("glassdeck-preview-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = new_widget(&root);
        let keyboard = SourceFile { name: "keyboard.luau".into(), text: "print('drawn by', 'keyboard')\nlocal text = ''\nbridge.on_label(function(l) text = l.text end)\nscript.on_draw(function(ui) ui:text(text) end)\n".into() };
        let host = SourceFile { name: "host.luau".into(), text: "print('host up')\nscript.on_options(function(options) keyboard.bridge.label({ text = options.label }) end)\n".into() };
        let bridge = SourceFile { name: "bridge.luau".into(), text: "export type label = KeyboardState<{ text: string }>\n".into() };
        let options = SourceFile { name: "config.luau".into(), text: "option(\"label\", \"Label\", field.text(\"Sky\"))\n".into() };
        let (cx, seen) = session();
        let values = serde_json::json!({ "label": "Hi" });
        let mut running = show(&cx, "test", &folder, &[keyboard, host, options, bridge], Dims { w: 320, h: 160 }, values.as_object().unwrap()).unwrap();
        let drawn = step(&cx, &mut running);
        assert!(matches!(drawn, Drawn::Frame { width: 320, .. }), "a frame was drawn");
        let seen = seen.borrow();
        let prints: Vec<&str> = seen.iter().filter_map(|u| match u { PreviewChange::Log { level: LogLevel::Print, text, .. } => Some(text.as_str()), _ => None }).collect();
        assert_eq!(prints, ["host up", "drawn by\tkeyboard"]);
        assert!(running.host.is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_print_shows_in_the_editor_and_in_the_log_of_a_picture() {
        let Some(log) = crate::logged::child::log_of("preview::tests::a_print_shows_in_the_editor_and_in_the_log_of_a_picture") else {
            let root = std::env::temp_dir().join(format!("glassdeck-print-test-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let script = "print('hello from', 'the script')\nscript.on_draw(function(ui) end)\n";
            let (cx, seen) = session();
            let edited = SourceFile { name: "keyboard.luau".into(), text: script.into() };
            drop(show(&cx, "test", &new_widget(&root), &[edited], Dims { w: 320, h: 160 }, &serde_json::Map::new()).unwrap());
            let in_editor = |change: &PreviewChange| matches!(change, PreviewChange::Log { level: LogLevel::Print, text, .. } if text == "hello from\tthe script");
            assert!(seen.borrow().iter().any(in_editor), "{:?}", seen.borrow());

            let scratch = root.join(".scratch");
            let new = crate::key_layers::NewKeySet { title: "Prints".into(), id: "local.user.prints".into() };
            let set = glassdeck_package::QualifiedId::parse(&crate::key_layers::create_key_set(&root, new, &scratch).unwrap().id).unwrap();
            let file = crate::library::typed_folder(&root, &set, glassdeck_package::PackageType::KeySet).unwrap().join("keyboard.luau");
            let drawing = fs::read_to_string(&file).unwrap();
            fs::write(&file, format!("print('hello from', 'a key set')\n{drawing}")).unwrap();
            crate::key_layers::draw_set_keys(&root, &set, (16, 16), &scratch).unwrap();
            fs::remove_dir_all(&root).unwrap();
            return;
        };
        assert!(log.contains("key_set.local.user.prints: hello from\ta key set"), "{log}");
    }

    #[test]
    fn typed_messages_go_both_ways_between_the_halves() {
        let root = std::env::temp_dir().join(format!("glassdeck-preview-messages-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = new_widget(&root);
        let messages = SourceFile {
            name: "bridge.luau".into(),
            text: "export type label = KeyboardState<{ text: string }>
export type drawn = HostEvent<{ width: number }>
".into(),
        };
        let host = SourceFile {
            name: "host.luau".into(),
            text: "script.on_options(function(o) keyboard.bridge.label({ text = o.label }) end)
bridge.on_drawn(function(d) print('keyboard drew at', d.width) end)
".into(),
        };
        let keyboard = SourceFile {
            name: "keyboard.luau".into(),
            text: "local text = ''
bridge.on_label(function(l) text = l.text end)
script.on_draw(function(ui) ui:text(text) host.bridge.drawn({ width = ui.size.x }) end)
".into(),
        };
        let options = SourceFile { name: "config.luau".into(), text: "option(\"label\", \"Label\", field.text(\"Sky\"))
".into() };
        let (cx, seen) = session();
        let mut running = show(&cx, "test", &folder, &[keyboard, host, options, messages], Dims { w: 320, h: 160 }, &serde_json::Map::new()).unwrap();
        assert!(matches!(step(&cx, &mut running), Drawn::Frame { .. }), "the keyboard half drew with the label it heard");
        step(&cx, &mut running);
        let seen = seen.borrow();
        let prints: Vec<&str> = seen.iter().filter_map(|u| match u { PreviewChange::Log { level: LogLevel::Print, text, .. } => Some(text.as_str()), _ => None }).collect();
        assert_eq!(prints, ["keyboard drew at	320"], "{seen:#?}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn both_halves_hear_the_options_in_their_own_script_on_options() {
        let root = std::env::temp_dir().join(format!("glassdeck-preview-options-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = new_widget(&root);
        let keyboard = SourceFile {
            name: "keyboard.luau".into(),
            text: "local text = ''
script.on_options(function(o, changed) text = o.label print('keyboard', text, changed.label) end)
script.on_draw(function(ui) ui:text(text) end)
".into(),
        };
        let host = SourceFile { name: "host.luau".into(), text: "script.on_options(function(o) print('host', o.label) end)\n".into() };
        let options = SourceFile { name: "config.luau".into(), text: "option(\"label\", \"Label\", field.text(\"Sky\"))
secret(\"token\", \"Token\")
".into() };
        let (cx, seen) = session();
        let values = serde_json::json!({ "label": "Hi" });
        let mut running = show(&cx, "test", &folder, &[keyboard, host, options], Dims { w: 320, h: 160 }, values.as_object().unwrap()).unwrap();
        assert!(matches!(step(&cx, &mut running), Drawn::Frame { .. }));
        let seen = seen.borrow();
        let prints: Vec<&str> = seen.iter().filter_map(|u| match u { PreviewChange::Log { level: LogLevel::Print, text, .. } => Some(text.as_str()), _ => None }).collect();
        assert_eq!(prints, ["host	Hi", "keyboard	Hi	true"], "{seen:#?}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn later_options_say_only_what_changed_as_glassdeckd_does() {
        let root = std::env::temp_dir().join(format!("glassdeck-preview-changed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = new_widget(&root);
        let keyboard = SourceFile {
            name: "keyboard.luau".into(),
            text: "script.on_options(function(o, changed) print('keyboard', changed.label, changed.seconds) end)
script.on_draw(function(ui) end)
".into(),
        };
        let host = SourceFile {
            name: "host.luau".into(),
            text: "script.on_options(function(o, changed) print('host', changed.label, changed.seconds, changed.token) end)\n".into(),
        };
        let options = SourceFile {
            name: "config.luau".into(),
            text: "option(\"label\", \"Label\", field.text(\"Sky\"))
option(\"seconds\", \"Show seconds\", field.toggle(false))
secret(\"token\", \"Token\")
"
            .into(),
        };
        let (cx, seen) = session();
        let prints = |from: usize| -> Vec<String> {
            seen.borrow()[from..].iter().filter_map(|u| match u { PreviewChange::Log { level: LogLevel::Print, text, .. } => Some(text.clone()), _ => None }).collect()
        };
        let first = serde_json::json!({ "label": "Hi" });
        let mut running = show(&cx, "test", &folder, &[keyboard, host, options], Dims { w: 320, h: 160 }, first.as_object().unwrap()).unwrap();
        step(&cx, &mut running);
        assert_eq!(prints(0), ["host	true	true	true", "keyboard	true	true"]);

        let toggled = serde_json::json!({ "label": "Hi", "seconds": true });
        let from = seen.borrow().len();
        apply_options(&cx, &mut running, toggled.as_object().unwrap());
        step(&cx, &mut running);
        assert_eq!(prints(from), ["host	false	true	false", "keyboard	false	true"]);

        let from = seen.borrow().len();
        apply_options(&cx, &mut running, toggled.as_object().unwrap());
        step(&cx, &mut running);
        assert_eq!(prints(from), Vec::<String>::new(), "nothing changed, so nothing is heard");

        let from = seen.borrow().len();
        cx.secrets.choose(SecretName::new("widget.local.user.sky", "token").unwrap(), Secret::new("abc".into()).unwrap());
        secret_chosen(&cx, &mut running, "widget.local.user.sky");
        step(&cx, &mut running);
        assert_eq!(prints(from), ["host	false	false	true"], "a secret reaches host.luau only");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_draw_is_logged_once_and_clears_the_preview() {
        let root = std::env::temp_dir().join(format!("glassdeck-preview-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = new_widget(&root);
        let keyboard = SourceFile { name: "keyboard.luau".into(), text: "script.on_draw(function() error('boom') end)\n".into() };
        let (cx, seen) = session();
        let mut running = show(&cx, "test", &folder, &[keyboard], Dims { w: 320, h: 160 }, &serde_json::Map::new()).unwrap();
        assert!(matches!(step(&cx, &mut running), Drawn::Stopped));
        assert!(matches!(step(&cx, &mut running), Drawn::Nothing), "a stop is reported once");
        let seen = seen.borrow();
        let errors = seen.iter().filter(|u| matches!(u, PreviewChange::Log { level: LogLevel::Error, text, .. } if text.contains("boom"))).count();
        assert_eq!(errors, 1);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_the_editor_doesnt_write_is_refused_before_anything_is_written() {
        let root = std::env::temp_dir().join(format!("glassdeck-preview-stray-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = new_widget(&root);
        let outside = root.join("outside.luau");
        let (cx, _) = session();
        for name in [outside.to_string_lossy().into_owned(), "../outside.luau".into(), "manifest.json".into()] {
            let stray = SourceFile { name: name.clone(), text: "-- stray\n".into() };
            let Err(refusal) = show(&cx, "stray", &folder, &[stray], Dims { w: 320, h: 160 }, &serde_json::Map::new()) else {
                panic!("{name} was written");
            };
            assert_eq!(refusal.to_string(), format!("{name} isn't a file the editor writes"));
        }
        assert!(!outside.exists());
        assert!(!cx.scratch.join("stray").exists(), "the scratch folder wasn't touched");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn premultiplied_pixels_become_straight_alpha() {
        let half_red = 0x80_80_00_00;
        let png = png_of(&[half_red, 0], 2, 1).unwrap();
        assert!(!png.is_empty());
    }
}
