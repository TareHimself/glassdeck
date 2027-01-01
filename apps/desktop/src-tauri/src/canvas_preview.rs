//! The canvas editor's preview: the editor's unsaved `canvas.slang` compiled by Slang as packing would,
//! drawn by glassdeck-gpu (the keyboard's own renderer) in a hidden OpenGL context, with `host.luau`
//! run by glassdeck-host. One thread owns the context. Frames go out as JPEGs, the inputs the script
//! wrote a few times a second, and prints and errors as log lines.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::offscreen::Offscreen;
use glassdeck_draw::{InputValue, render_size};
use glassdeck_gpu::program::CanvasProgram;
use glassdeck_gpu::script::CanvasScript;
use glassdeck_gpu::state::ScriptCrashed;
use glassdeck_host::{HostSide, Media, PackageOptions, Services, Sources, Stores, Wake};
use glassdeck_luau::{Print, no_print};
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;
use glassdeck_luau::options::{Secrets, Values};
use glassdeck_package::{ArmCode, CanvasFiles, CanvasSource, Deck, HOST_SCRIPT, InputField, KEYBOARD_SCRIPT, CONFIG_SCRIPT, TargetFormat, is_blank_script};
use glassdeck_slang::Slang;
use glassdeck_slang::pack::{CANVAS_SOURCE, CanvasSources, compile_arm};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::effect_preview::LAYOUT;
use crate::library::SourceFile;
use crate::script_log;
use crate::secrets::ChosenSecrets;
use crate::preview::{Heard, LogLevel, LogSource, PreviewRun, changed_since};
use crate::trial::{self, Trial};

/// The fastest the preview draws, whatever the canvas asks for.
const MAX_FPS: u32 = 30;
const JPEG_QUALITY: u8 = 82;
/// A still's width, the same as a video background's preview image
const STILL_WIDTH: u32 = 480;
const INPUTS_EVERY: Duration = Duration::from_millis(200);
const IDLE: Duration = Duration::from_secs(1);

/// An input `keyboard.luau` wrote, for the shader.
#[derive(Clone, Debug, Serialize, Type)]
pub struct InputUpdate {
    pub name: String,
    pub value: InputPayload,
}

/// An input's new value, the way the shader takes it.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputPayload {
    /// One to four floats: a float or a vector
    Float { values: Vec<f32> },
    Uint { value: u32 },
    Array { values: Vec<f32> },
}

impl InputUpdate {
    fn of(name: &str, value: &InputValue) -> Self {
        let value = match value {
            InputValue::Float(values) => InputPayload::Float { values: values.clone() },
            InputValue::Uint(value) => InputPayload::Uint { value: *value },
            InputValue::Array(values) => InputPayload::Array { values: values.clone() },
        };
        Self { name: name.to_owned(), value }
    }
}

/// A pass the preview draws before the canvas: its shader, and the target it draws into.
#[derive(Clone, Debug, Serialize, Type)]
pub struct PreviewPass {
    pub fragment: String,
    pub writes: String,
}

/// A target as the preview makes it, at its size in pixels.
#[derive(Clone, Debug, Serialize, Type)]
pub struct PreviewTarget {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: PreviewFormat,
    pub feedback: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PreviewFormat {
    Rgba8,
    Rgba16f,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct InputReading {
    pub name: String,
    pub values: Vec<f32>,
}

/// Something the canvas preview did, in the run it belongs to.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct CanvasUpdate {
    pub run: PreviewRun,
    pub change: CanvasChange,
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CanvasChange {
    /// A run's shaders, compiled to GLSL ES 3.00 (what the keyboard runs, and WebGL2 too): the passes
    /// drawn first into their targets, then the canvas at its size
    Program { fragment: String, width: u32, height: u32, passes: Vec<PreviewPass>, targets: Vec<PreviewTarget> },
    /// One frame: the clock, and the inputs `keyboard.luau` wrote since the last one
    Frame { time: f32, delta: f32, index: u32, inputs: Vec<InputUpdate> },
    /// Nothing to show: the canvas didn't compile, or stopped on an error
    Cleared,
    Inputs { inputs: Vec<InputReading> },
    Log { source: LogSource, level: LogLevel, text: String },
    /// The edit didn't start (it doesn't compile, or its script's top level failed); the last working run
    /// goes on, its program sent again for the new run
    Held { error: crate::script_errors::ScriptError },
    /// The run stopped on an error, also logged once
    Failed { error: crate::script_errors::ScriptError },
}

pub enum Command {
    /// `package` is the library's canvas being edited or shown, whose secrets host.luau gets
    Show { run: PreviewRun, package: Option<String>, files: Vec<SourceFile>, values: serde_json::Map<String, serde_json::Value> },
    Options(serde_json::Map<String, serde_json::Value>),
    /// A secret of this package was typed in: its host.luau gets it
    SecretChosen(String),
    Play(bool),
    Restart,
    Stop,
    /// A key of the layout, by its index, went down or came up
    Key { key: u16, down: bool },
    /// A `net` answer arrived for host.luau
    Answered,
    /// The window was shown or hidden; hidden, the canvas holds still and nothing is drawn
    Visible(bool),
}

pub struct CanvasPreview(Mutex<Sender<Command>>);

impl CanvasPreview {
    pub fn start(app: AppHandle, native: Option<PathBuf>, secrets: Arc<ChosenSecrets>) -> Self {
        let (tx, rx) = mpsc::channel();
        let answered = tx.clone();
        let wake: Wake = Arc::new(move || drop(answered.send(Command::Answered)));
        std::thread::Builder::new()
            .name("canvas preview".into())
            .spawn(move || run(app, native, rx, wake, secrets))
            .expect("starting the canvas preview thread");
        Self(Mutex::new(tx))
    }

    pub fn send(&self, command: Command) {
        let sent = self.0.lock().expect("the canvas preview sender isn't poisoned").send(command);
        if sent.is_err() {
            eprintln!("the canvas preview thread has stopped");
        }
    }
}

type Out = Rc<dyn Fn(CanvasChange)>;

struct Session {
    out: Out,
    native: Option<PathBuf>,
    slang: Option<Slang>,
    shaders: CompiledShaders,
    services: Services,
    wake: Wake,
    secrets: Arc<ChosenSecrets>,
}

/// How many compiled shaders a session keeps: a canvas shown again, back on the Overview or a library
/// card hovered again, starts without Slang.
const KEPT_SHADERS: usize = 8;

/// The shaders a session compiled lately, the newest last.
#[derive(Default)]
struct CompiledShaders(VecDeque<(CanvasSource, ArmCode)>);

impl CompiledShaders {
    fn get(&self, source: &CanvasSource) -> Option<&ArmCode> {
        self.0.iter().find(|(kept, _)| kept == source).map(|(_, code)| code)
    }

    fn keep(&mut self, source: CanvasSource, code: ArmCode) {
        if self.0.len() == KEPT_SHADERS {
            self.0.pop_front();
        }
        self.0.push_back((source, code));
    }
}

/// The canvas's clock: it runs while playing and holds still while paused.
#[derive(Clone, Copy)]
struct Clock {
    base: f32,
    since: Option<Instant>,
}

impl Clock {
    fn started(now: Instant) -> Self {
        Self { base: 0.0, since: Some(now) }
    }

    fn at(self, now: Instant) -> f32 {
        self.base + self.since.map_or(0.0, |since| now.saturating_duration_since(since).as_secs_f32())
    }

    fn played(self, playing: bool, now: Instant) -> Self {
        match (playing, self.since) {
            (true, None) => Self { base: self.base, since: Some(now) },
            (false, Some(_)) => Self { base: self.at(now), since: None },
            _ => self,
        }
    }
}

/// A canvas running live: its script and host half here, its shader in the webview.
struct Running {
    files: CanvasFiles,
    script: Option<CanvasScript>,
    /// Every input's latest value, as the script last wrote it
    values: BTreeMap<String, InputValue>,
    host: Option<HostSide>,
    clock: Clock,
    last: Option<f32>,
    index: u32,
    /// The first frame has gone out (so every input has been written)
    started: bool,
    frame: Duration,
    next_frame: Instant,
    inputs_sent: Option<Instant>,
    /// Send every input on the next frame, not only the ones just written: a held run's new viewer has none
    resend: bool,
    package: Option<String>,
    heard: Option<Heard>,
    /// What `keyboard.luau` was last sent from the options, given again when it restarts
    keyboard_options: Option<Vec<u8>>,
}

fn run(app: AppHandle, native: Option<PathBuf>, rx: Receiver<Command>, wake: Wake, secrets: Arc<ChosenSecrets>) {
    let current = Rc::new(Cell::new(PreviewRun(0)));
    let stamp = Rc::clone(&current);
    let out: Out = Rc::new(move |change| {
        if let Err(e) = (CanvasUpdate { run: stamp.get(), change }).emit(&app) {
            eprintln!("emitting a canvas preview update: {e}");
        }
    });
    let mut cx = Session { out, native, slang: None, shaders: CompiledShaders::default(), services: Services::new(Media::watched(), Stores::in_memory()), wake, secrets };
    let mut running: Option<Running> = None;
    let mut playing = true;
    let mut hidden = false;
    loop {
        let wait = if hidden { crate::preview::HIDDEN_WAIT } else { running.as_ref().map_or(IDLE, |r| wait_for(r, playing, Instant::now())) };
        match rx.recv_timeout(wait) {
            Ok(Command::Show { run, package, files, values }) => {
                current.set(run);
                let shown = label(package.as_deref()).to_owned();
                match show(&mut cx, package, &files, &values) {
                    Ok(mut started) => {
                        if let Some(r) = running.take() {
                            started.clock = r.clock;
                        }
                        started.clock = started.clock.played(playing, Instant::now());
                        running = Some(started);
                    }
                    Err(e) => cx.not_shown(running.as_mut(), &shown, &e),
                }
            }
            Ok(Command::Options(values)) => {
                if let Some(r) = &mut running {
                    apply_options(&cx, r, &values);
                }
            }
            Ok(Command::SecretChosen(package)) => {
                if let Some(r) = &mut running
                    && r.package.as_deref() == Some(package.as_str())
                    && let Some(values) = r.heard.as_ref().map(|heard| heard.values.clone())
                {
                    apply_options(&cx, r, &values);
                }
            }
            Ok(Command::Play(play)) => {
                playing = play;
                if let Some(r) = &mut running {
                    r.clock = r.clock.played(play, Instant::now());
                }
            }
            Ok(Command::Restart) => {
                if let Some(r) = &mut running
                    && let Err(e) = restart(&cx, r, playing)
                {
                    script_log::preview_failed(label(r.package.as_deref()), &e);
                    cx.log(LogSource::Keyboard, LogLevel::Error, format!("{e:#}"));
                    running = None;
                }
            }
            Ok(Command::Stop) => {
                running = None;
                playing = true;
            }
            Ok(Command::Key { key, down }) => {
                if let Some(r) = &mut running
                    && let Err(e) = press(r, key, down)
                {
                    cx.stopped(r, &e);
                    running = None;
                }
            }
            Ok(Command::Visible(visible)) => {
                hidden = !visible;
                if let Some(r) = &mut running {
                    r.clock = r.clock.played(playing && visible, Instant::now());
                    r.next_frame = Instant::now();
                }
            }
            Ok(Command::Answered) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if hidden {
            continue;
        }
        if let Some(r) = &mut running
            && let Err(e) = step(&cx, r, playing)
        {
            cx.stopped(r, &e);
            running = None;
        }
    }
}

/// What the log calls a canvas. One from the New dialog isn't a package yet.
pub fn label(package: Option<&str>) -> &str {
    package.unwrap_or("canvas preview")
}

impl Session {
    fn log(&self, source: LogSource, level: LogLevel, text: String) {
        (self.out)(CanvasChange::Log { source, level, text });
    }

    /// `package` couldn't start, so what was running goes on.
    fn not_shown(&self, running: Option<&mut Running>, package: &str, e: &anyhow::Error) {
        // An edit that doesn't compile yet is only for its editor.
        if running.as_ref().is_none_or(|r| label(r.package.as_deref()) != package) {
            script_log::preview_failed(package, e);
        }
        let Some(r) = running else {
            self.log(LogSource::Pack, LogLevel::Error, format!("{e:#}"));
            (self.out)(CanvasChange::Cleared);
            return;
        };
        (self.out)(CanvasChange::Held { error: crate::script_errors::ScriptError::of(e) });
        (self.out)(program_change(&r.files));
        (r.started, r.resend, r.next_frame) = (false, true, Instant::now());
    }

    /// The run stopped on `e`: logged once, and nothing left showing.
    fn stopped(&self, running: &Running, e: &anyhow::Error) {
        script_log::preview_failed(label(running.package.as_deref()), e);
        self.log(LogSource::Keyboard, LogLevel::Error, format!("{e:#}"));
        (self.out)(CanvasChange::Failed { error: crate::script_errors::ScriptError::of(e) });
        (self.out)(CanvasChange::Cleared);
    }

    fn printer(&self, source: LogSource) -> Print {
        let out = Rc::clone(&self.out);
        Rc::new(move |text| out(CanvasChange::Log { source, level: LogLevel::Print, text }))
    }

    /// Slang, loaded on first use and kept.
    fn slang(&mut self) -> Result<&Slang> {
        if self.slang.is_none() {
            let native = self.native.as_ref().context("couldn't find the folder with the native libraries")?;
            self.slang = Some(Slang::load(native).context("loading Slang")?);
        }
        Ok(self.slang.as_ref().expect("loaded above"))
    }

    /// The shader's code, compiled now unless this session compiled the same shader lately.
    fn code(&mut self, source: &CanvasSource) -> Result<ArmCode> {
        if let Some(code) = self.shaders.get(source) {
            return Ok(code.clone());
        }
        let code = compile_arm(self.slang()?, source, CANVAS_SOURCE)?;
        self.shaders.keep(source.clone(), code.clone());
        Ok(code)
    }
}

fn wait_for(r: &Running, playing: bool, now: Instant) -> Duration {
    let host = r.host.as_ref().and_then(HostSide::next_timer);
    let timer = r.script.as_ref().and_then(CanvasScript::next_timer);
    let frame = playing.then_some(r.next_frame);
    [host, timer, frame].into_iter().flatten().map(|at| at.saturating_duration_since(now)).chain([IDLE]).min().unwrap_or(IDLE)
}

/// Hands a key going down or up to `keyboard.luau`, and draws the next frame straight away.
fn press(r: &mut Running, key: u16, down: bool) -> Result<()> {
    let Some(script) = &r.script else { return Ok(()) };
    script.deliver_key(key, down)?;
    r.next_frame = Instant::now();
    Ok(())
}

/// Runs the host half, hands what it sent to `keyboard.luau`, and draws a frame when one is due.
fn step(cx: &Session, r: &mut Running, playing: bool) -> Result<()> {
    let now = Instant::now();
    if let Some(host) = &r.host {
        if let Err(e) = host.run_timers(now).and_then(|()| host.run_answers()) {
            script_log::preview_failed(label(r.package.as_deref()), &e);
            cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}; host.luau stopped"));
            r.host = None;
        } else if let Some(payload) = host.take_options() {
            if let Some(script) = &r.script {
                script.deliver_options(&payload)?;
            }
            r.keyboard_options = Some(payload);
            r.next_frame = now;
        }
    }
    if let (Some(host), Some(script)) = (&r.host, &r.script) {
        for sent in host.take_messages() {
            script.deliver_message(sent.message, &sent.payload)?;
            r.next_frame = now;
        }
    }
    if now < r.next_frame {
        return Ok(());
    }
    r.next_frame = now + r.frame;
    let time = r.clock.at(now);
    let delta = r.last.map_or(0.0, |last| time - last);
    let changes = match &r.script {
        Some(script) => {
            script.frame(time, delta, r.index, now)?;
            if !r.started {
                let unwritten = script.unwritten();
                ensure!(unwritten.is_empty(), "keyboard.luau didn't set these inputs: {}", unwritten.join(", "));
            }
            script.take_changes()
        }
        None => BTreeMap::new(),
    };
    if playing || !r.started || !changes.is_empty() {
        let sent = if std::mem::take(&mut r.resend) { r.values.iter().chain(&changes).collect::<BTreeMap<_, _>>() } else { changes.iter().collect() };
        let inputs = sent.into_iter().map(|(name, value)| InputUpdate::of(name, value)).collect();
        (cx.out)(CanvasChange::Frame { time, delta, index: r.index, inputs });
        r.last = Some(time);
        r.index = r.index.wrapping_add(1);
        r.started = true;
        r.values.extend(changes);
    }
    if r.inputs_sent.is_none_or(|at| now.saturating_duration_since(at) >= INPUTS_EVERY) {
        r.inputs_sent = Some(now);
        (cx.out)(CanvasChange::Inputs { inputs: readings(&r.files.canvas.inputs, &r.values) });
    }
    if !playing {
        r.next_frame = now + IDLE;
    }
    Ok(())
}

/// The inputs written so far, in the order `[Inputs]` declares them.
fn readings(fields: &[InputField], written: &BTreeMap<String, InputValue>) -> Vec<InputReading> {
    fields
        .iter()
        .filter_map(|field| {
            let values = match written.get(&field.name)? {
                InputValue::Float(v) | InputValue::Array(v) => v.clone(),
                InputValue::Uint(n) => vec![*n as f32],
            };
            Some(InputReading { name: field.name.clone(), values })
        })
        .collect()
}

fn apply_options(cx: &Session, r: &mut Running, values: &serde_json::Map<String, serde_json::Value>) {
    let Some(host) = &r.host else { return };
    let secrets = match r.package.as_deref().map(|package| cx.secrets.for_host(package, host.first())) {
        Some(Ok(secrets)) => secrets,
        Some(Err(e)) => {
            cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
            r.heard.as_ref().map(|heard| heard.secrets.clone()).unwrap_or_default()
        }
        None => Secrets::new(),
    };
    let now = Heard { values: values.clone(), secrets };
    let changed = changed_since(r.heard.as_ref(), &now);
    if changed.as_ref().is_some_and(BTreeSet::is_empty) {
        return;
    }
    let chosen = host.first().resolve_stored(&now.values);
    script_log::dropped_options(label(r.package.as_deref()), &chosen.dropped);
    if let Err(e) = host.apply_options(&chosen.values, &now.secrets, changed.as_ref()) {
        cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
    }
    r.heard = Some(now);
}

/// The editor's text for one script, or `None` when it's missing or blank.
fn script<'a>(files: &'a [SourceFile], name: &str) -> Option<&'a str> {
    files.iter().find(|f| f.name == name).map(|f| f.text.as_str()).filter(|text| !is_blank_script(text))
}

/// The editor's files compiled for the GPU, with the scripts the host half runs.
pub(crate) struct Compiled<'a> {
    pub(crate) files: CanvasFiles,
    options: Option<&'a str>,
    host: Option<&'a str>,
}

pub(crate) fn compile<'a>(slang: &Slang, files: &'a [SourceFile]) -> Result<Compiled<'a>> {
    let sources = sources_of(files)?;
    let code = compile_arm(slang, &sources.source(), CANVAS_SOURCE)?;
    Ok(compiled(code, &sources))
}

fn sources_of(files: &[SourceFile]) -> Result<CanvasSources<'_>> {
    let shader = files.iter().find(|f| f.name == CANVAS_SOURCE).map(|f| f.text.as_str()).with_context(|| format!("{CANVAS_SOURCE} is missing"))?;
    Ok(CanvasSources {
        shader,
        path: CANVAS_SOURCE,
        keyboard: script(files, KEYBOARD_SCRIPT),
        options: script(files, CONFIG_SCRIPT),
        host: script(files, HOST_SCRIPT),
        messages: script(files, glassdeck_package::BRIDGE_SCRIPT),
    })
}

fn compiled<'a>(code: ArmCode, sources: &CanvasSources<'a>) -> Compiled<'a> {
    let files = CanvasFiles {
        canvas: code.canvas,
        fragment: code.fragment,
        passes: code.passes,
        script: sources.keyboard.map(str::to_owned),
        messages: sources.messages.map(str::to_owned),
    };
    Compiled { files, options: sources.options, host: sources.host }
}

/// The canvas at `at` seconds, as a JPEG: options at their defaults, and nothing from the PC (no
/// host.luau, so no media, network or timers), the way it first appears. A canvas with a history has it built up over the seconds
/// before. Makes its own GL context, so any thread may call it.
pub fn render_still(slang: &Slang, files: &[SourceFile], at: f32) -> Result<Vec<u8>> {
    let compiled = compile(slang, files)?;
    let offscreen = Offscreen::new(render_size(compiled.files.canvas.scale))?;
    let mut program = CanvasProgram::new(&offscreen.gl, compiled.files, script_log::printer("canvas still"), LAYOUT)?;
    if let Some(source) = compiled.options {
        let options = PackageOptions::new(source)?;
        let defaults = options.first().resolve(&Values::new()).values;
        options.apply(&defaults, None)?;
        if let Some(payload) = options.take_for_keyboard() {
            program.state.deliver_options(&payload)?;
        }
    }
    let size = offscreen.size();
    for seconds in still_frames(&program.state.canvas, at) {
        program.draw(&offscreen.gl, offscreen.framebuffer(), size, seconds)?;
    }
    jpeg_bytes(&offscreen.read_rgb(), size, STILL_WIDTH)
}

/// Runs the canvas with both halves until it has drawn its first frames. Makes its own GL context. The
/// outer error means it couldn't be tried.
pub fn try_canvas(slang: &Slang, files: &[SourceFile], deck: &Rc<Deck>) -> Result<Trial> {
    let compiled = match compile(slang, files) {
        Ok(compiled) => compiled,
        Err(e) => return Ok(Trial::failed(&e)),
    };
    let offscreen = Offscreen::new(render_size(compiled.files.canvas.scale))?;
    let host = match trial::start_host(deck, Some(MAX_SCRIPT_PAYLOAD_LEN)) {
        Ok(host) => host,
        Err(e) => return Ok(Trial::failed(&e)),
    };
    let period = 1.0 / compiled.files.canvas.frame_rate as f32;
    let mut program = match CanvasProgram::new(&offscreen.gl, compiled.files, no_print(), LAYOUT) {
        Ok(program) => program,
        Err(e) => return Ok(canvas_failed(&e)),
    };
    for frame in 0..TRIAL_FRAMES {
        if let Some(host) = &host {
            if let Err(e) = host.run_timers(Instant::now()).and_then(|()| host.run_answers()) {
                return Ok(Trial::failed(&e));
            }
            let delivered = host
                .take_options()
                .map_or(Ok(()), |payload| program.state.deliver_options(&payload))
                .and_then(|()| host.take_messages().iter().try_for_each(|sent| program.state.deliver_message(sent.message, &sent.payload)));
            if let Err(e) = delivered {
                return Ok(canvas_failed(&e));
            }
        }
        if let Err(e) = program.draw(&offscreen.gl, offscreen.framebuffer(), offscreen.size(), frame as f32 * period) {
            return Ok(canvas_failed(&e));
        }
    }
    Ok(Trial::Works)
}

const TRIAL_FRAMES: u32 = 3;

/// Only the script can be at fault here, as the PC's GPU isn't the keyboard's.
fn canvas_failed(error: &anyhow::Error) -> Trial {
    match error.downcast_ref() {
        Some(ScriptCrashed(why)) => Trial::Crashed(why.clone()),
        None => Trial::Unknown(format!("{error:#}")),
    }
}

/// How much history a still with feedback is drawn from: enough for trails to settle.
const STILL_HISTORY: f32 = 3.0;

/// The moments a still draws: just `at`, or with feedback each frame of the seconds leading up to it.
fn still_frames(canvas: &glassdeck_package::Canvas, at: f32) -> Vec<f32> {
    if !canvas.targets.iter().any(|t| t.feedback) {
        return vec![at];
    }
    let period = 1.0 / canvas.frame_rate as f32;
    let first = (at - STILL_HISTORY).max(0.0);
    let count = ((at - first) / period).floor() as usize;
    (0..count).map(|n| first + n as f32 * period).chain([at]).collect()
}

/// The canvas's shaders and targets, for the preview to draw.
fn program_change(files: &CanvasFiles) -> CanvasChange {
    let (width, height) = render_size(files.canvas.scale);
    let passes = files.canvas.passes.iter().zip(&files.passes).map(|(pass, fragment)| PreviewPass { fragment: fragment.clone(), writes: pass.writes.clone() }).collect();
    let targets = files
        .canvas
        .targets
        .iter()
        .map(|target| {
            let (width, height) = render_size(target.scale);
            let format = match target.format {
                TargetFormat::Rgba8 => PreviewFormat::Rgba8,
                TargetFormat::Rgba16f => PreviewFormat::Rgba16f,
            };
            PreviewTarget { name: target.name.clone(), width, height, format, feedback: target.feedback }
        })
        .collect();
    CanvasChange::Program { fragment: files.fragment.clone(), width, height, passes, targets }
}

/// Compiles the editor's files and starts the canvas and its host half.
fn show(cx: &mut Session, package: Option<String>, files: &[SourceFile], values: &serde_json::Map<String, serde_json::Value>) -> Result<Running> {
    let canvas = sources_of(files)?;
    let compiled = compiled(cx.code(&canvas.source())?, &canvas);
    let sources = (compiled.options, compiled.host);
    let files = compiled.files;
    let script = load_script(cx, &files)?;
    (cx.out)(program_change(&files));
    let host_sources = Sources {
        label: "host.luau".into(),
        options: sources.0.map(str::to_owned),
        host: sources.1.map(str::to_owned),
        resources: None,
        live: true,
        message_limit: Some(MAX_SCRIPT_PAYLOAD_LEN),
        print: cx.printer(LogSource::Host),
        messages: files.messages.clone(),
        wake: Some(Arc::clone(&cx.wake)),
        package: None,
    };
    // A preview has no keyboard to lose: keyboard.connected() stays true and script.on_keyboard never fires.
    let host = HostSide::start(host_sources, &cx.services).unwrap_or_else(|e| {
        cx.log(LogSource::Host, LogLevel::Error, format!("{e:#}"));
        None
    });
    let fps = files.canvas.frame_rate.clamp(1, MAX_FPS);
    let now = Instant::now();
    let mut running = Running {
        files,
        script,
        values: BTreeMap::new(),
        host,
        clock: Clock::started(now),
        last: None,
        index: 0,
        started: false,
        frame: Duration::from_secs(1) / fps,
        next_frame: now,
        inputs_sent: None,
        resend: false,
        package,
        heard: None,
        keyboard_options: None,
    };
    apply_options(cx, &mut running, values);
    Ok(running)
}

/// `keyboard.luau`, ready for its first frame; a canvas without one has none.
fn load_script(cx: &Session, files: &CanvasFiles) -> Result<Option<CanvasScript>> {
    match &files.script {
        Some(source) => Ok(Some(CanvasScript::load(source, files.messages.as_deref(), &files.canvas.inputs, cx.printer(LogSource::Keyboard), LAYOUT)?)),
        None => Ok(None),
    }
}

/// Starts the canvas's script over from its first frame, at time 0.
fn restart(cx: &Session, r: &mut Running, playing: bool) -> Result<()> {
    r.script = load_script(cx, &r.files)?;
    if let (Some(script), Some(payload)) = (&r.script, &r.keyboard_options) {
        script.deliver_options(payload)?;
    }
    r.last = None;
    r.index = 0;
    r.started = false;
    let now = Instant::now();
    r.clock = Clock::started(now).played(playing, now);
    r.next_frame = now;
    Ok(())
}

/// 0RGB pixels as JPEG bytes, scaled down to at most `max_width`.
fn jpeg_bytes(pixels: &[u32], (width, height): (u32, u32), max_width: u32) -> Result<Vec<u8>> {
    let rgb: Vec<u8> = pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    let mut image = RgbImage::from_raw(width, height, rgb).context("the frame's data doesn't match its size")?;
    if width > max_width {
        image = image::imageops::thumbnail(&image, max_width, height * max_width / width);
    }
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY).encode_image(&image).context("encoding a frame")?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_holds_while_paused_and_carries_on_after() {
        let start = Instant::now();
        let second = |n: u64| start + Duration::from_secs(n);
        let clock = Clock::started(start);
        assert_eq!(clock.at(second(2)), 2.0);
        let paused = clock.played(false, second(2));
        assert_eq!(paused.at(second(10)), 2.0);
        let resumed = paused.played(true, second(10));
        assert_eq!(resumed.at(second(13)), 5.0);
        assert_eq!(resumed.played(true, second(20)).at(second(20)), 12.0, "playing again changes nothing");
    }

    /// A session whose updates all land in the returned list
    fn recording(native: PathBuf) -> (Session, Rc<std::cell::RefCell<Vec<CanvasChange>>>) {
        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let cx = Session {
            out: Rc::new(move |update| sink.borrow_mut().push(update)),
            native: Some(native),
            slang: None,
            shaders: CompiledShaders::default(),
            services: Services::new(Media::nothing(), Stores::in_memory()),
            wake: Arc::new(|| {}),
            secrets: crate::preview::no_secrets(),
        };
        (cx, seen)
    }

    fn ink_files() -> Vec<SourceFile> {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content/canvases/ink");
        [CANVAS_SOURCE, KEYBOARD_SCRIPT]
            .into_iter()
            .map(|name| SourceFile { name: name.to_owned(), text: std::fs::read_to_string(folder.join(name)).unwrap() })
            .collect()
    }

    #[test]
    fn the_new_canvas_template_compiles_and_draws_a_frame() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let (mut cx, seen) = recording(native);
        let mut running = show(&mut cx, None, &crate::backgrounds::canvas_template(), &serde_json::Map::new()).unwrap();
        step(&cx, &mut running, true).unwrap();
        let seen = seen.borrow();
        let program = seen.iter().position(|u| matches!(u, CanvasChange::Program { fragment, .. } if fragment.starts_with("#version 300 es")));
        let frame = seen.iter().position(|u| matches!(u, CanvasChange::Frame { index: 0, .. }));
        assert!(program.is_some() && frame.is_some() && program < frame, "the shader, then the first frame: {seen:?}");
        let Some(CanvasChange::Frame { inputs, .. }) = frame.map(|i| &seen[i]) else { unreachable!("found above") };
        assert!(!inputs.is_empty(), "the first frame writes the inputs the gradient's script sets");
    }

    #[test]
    fn a_still_does_not_run_host_luau() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let slang = Slang::load(&native).unwrap();
        let mut files = crate::backgrounds::canvas_template();
        let fetching = "script.on_options(function() net.get(\"https://api.example.com/\") end)
";
        files.iter_mut().find(|f| f.name == HOST_SCRIPT).expect("the template has a host.luau").text = fetching.into();
        let jpeg = render_still(&slang, &files, 0.0).expect("a still, though host.luau would reach the network");
        assert_eq!(&jpeg[..3], &[0xFF, 0xD8, 0xFF], "a JPEG");
    }

    #[test]
    fn a_session_keeps_its_last_shaders_and_drops_the_oldest() {
        let source = |n: usize| CanvasSource { shader: format!("shader {n}"), scripted: false };
        let code = |n: usize| ArmCode {
            canvas: glassdeck_package::Canvas { scale: 1.0, frame_rate: 30, inputs: Vec::new(), targets: Vec::new(), passes: Vec::new() },
            fragment: format!("code {n}"),
            passes: Vec::new(),
        };
        let mut shaders = CompiledShaders::default();
        for n in 0..=KEPT_SHADERS {
            shaders.keep(source(n), code(n));
        }
        assert_eq!(shaders.get(&source(0)), None, "the oldest went to make room");
        assert_eq!(shaders.get(&source(1)), Some(&code(1)));
        assert_eq!(shaders.get(&source(KEPT_SHADERS)), Some(&code(KEPT_SHADERS)));
        assert_eq!(shaders.get(&CanvasSource { shader: "shader 1".into(), scripted: true }), None, "a script changes the glue, so the code");
    }

    #[test]
    fn showing_a_canvas_again_reuses_its_compiled_shader() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let (mut cx, _) = recording(native);
        let files = ink_files();
        let values = serde_json::Map::new();
        drop(show(&mut cx, None, &files, &values).unwrap());
        drop(show(&mut cx, None, &files, &values).unwrap());
        assert_eq!(cx.shaders.0.len(), 1, "compiled once");
    }

    /// A key clicked on the preview reaches Ink's keyboard.luau, which hands where it is to the shader in
    /// the very next frame.
    #[test]
    fn a_pressed_key_reaches_the_canvas_script() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let (mut cx, seen) = recording(native);
        let mut running = show(&mut cx, None, &ink_files(), &serde_json::Map::new()).unwrap();
        step(&cx, &mut running, true).unwrap();
        let layout = glassdeck_layout::Layout::new(LAYOUT);
        let key = layout.keys.len() / 2;
        let middle = layout.keys[key].x + layout.keys[key].width / 2.0;
        seen.borrow_mut().clear();
        press(&mut running, key as u16, true).unwrap();
        step(&cx, &mut running, true).unwrap();
        let seen = seen.borrow();
        let press_x = seen.iter().find_map(|change| match change {
            CanvasChange::Frame { inputs, .. } => inputs.iter().find(|input| input.name == "pressX").map(|input| input.value.clone()),
            _ => None,
        });
        let Some(InputPayload::Array { values }) = press_x else { panic!("a frame with pressX right after the press: {seen:?}") };
        assert!((values[0] - middle).abs() < 0.5, "the newest press is at the key's middle, {middle}: {values:?}");
    }

    /// Ink's keyboard.luau hears a key and writes it into the inputs, and its shader's dye rises from under that key.
    #[test]
    fn ink_pushes_dye_out_from_under_a_pressed_key() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let slang = Slang::load(&native).unwrap();
        let files = ink_files();
        let compiled = compile(&slang, &files).unwrap();
        let offscreen = Offscreen::new(render_size(compiled.files.canvas.scale)).unwrap();
        let mut program = CanvasProgram::new(&offscreen.gl, compiled.files, no_print(), LAYOUT).unwrap();
        let size = offscreen.size();
        let layout = glassdeck_layout::Layout::new(LAYOUT);
        let key = layout.keys.iter().position(|k| k.x + k.width / 2.0 < 500.0 && k.y > 600.0).expect("a key at the bottom left");
        let mut seconds = 0.0;
        let mut run = |program: &mut CanvasProgram, for_seconds: f32| {
            for _ in 0..(for_seconds * 60.0) as u32 {
                seconds += 1.0 / 60.0;
                program.draw(&offscreen.gl, offscreen.framebuffer(), size, seconds).unwrap();
            }
        };
        run(&mut program, 0.1);
        program.state.deliver_key(key as u16, true).unwrap();
        run(&mut program, 0.6);
        program.state.deliver_key(key as u16, false).unwrap();
        run(&mut program, 0.3);

        let pixels = offscreen.read_rgb();
        let brightness = |(x, y): (f32, f32)| {
            let (column, row) = ((x / 1920.0 * size.0 as f32) as usize, (y / 1080.0 * size.1 as f32) as usize);
            let p = pixels[row * size.0 as usize + column];
            ((p >> 16) & 0xFF) + ((p >> 8) & 0xFF) + (p & 0xFF)
        };
        let pressed = layout.keys[key];
        let above_key = (pressed.x + pressed.width / 2.0, pressed.y - pressed.height);
        let far = (1920.0 - above_key.0, above_key.1);
        assert!(brightness(above_key) > 150, "dye just above the key: {}", brightness(above_key));
        assert!(brightness(far) < 40, "the far side of the board stays dark: {}", brightness(far));
    }

    /// e2e/canvas.spec.ts draws this fixture in WebGL2; it must stay the shader the gradient packs.
    #[test]
    fn the_webgl_fixture_is_the_packed_gradient_shader() {
        let deck = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/glassdeck-gpu/builtin/gradient.board");
        let packed = glassdeck_package::Board::open(&deck).unwrap().bytes("shader.essl").unwrap();
        let fixture = include_bytes!("../../e2e/fixtures/gradient.essl");
        assert!(packed == fixture, "copy shader.essl out of builtin/gradient.board into apps/desktop/e2e/fixtures/gradient.essl");
    }

    #[test]
    fn stills_are_scaled_down_to_their_width() {
        let pixels = vec![0x00ff_8000u32; 1920 * 1080];
        let decoded = image::load_from_memory(&jpeg_bytes(&pixels, (1920, 1080), STILL_WIDTH).unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (STILL_WIDTH, 270));
    }

    /// After a lot of presses and a pause, Ink's fluid is still again: a press then rises just as it does
    /// on a canvas that had none, instead of being thrown about by flow that kept speeding itself up.
    #[test]
    fn ink_settles_after_a_lot_of_presses() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let slang = Slang::load(&native).unwrap();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content/canvases/ink");
        let files: Vec<SourceFile> = [CANVAS_SOURCE, KEYBOARD_SCRIPT]
            .into_iter()
            .map(|name| SourceFile { name: name.to_owned(), text: std::fs::read_to_string(folder.join(name)).unwrap() })
            .collect();
        let keys = glassdeck_layout::Layout::new(LAYOUT).keys.len();
        let last_press = |busy: bool| {
            let compiled = compile(&slang, &files).unwrap();
            let offscreen = Offscreen::new(render_size(compiled.files.canvas.scale)).unwrap();
            let mut program = CanvasProgram::new(&offscreen.gl, compiled.files, no_print(), LAYOUT).unwrap();
            let size = offscreen.size();
            let mut frame = 0;
            let mut run = |program: &mut CanvasProgram, frames: u32| {
                for _ in 0..frames {
                    frame += 1;
                    program.draw(&offscreen.gl, offscreen.framebuffer(), size, frame as f32 / 60.0).unwrap();
                }
            };
            let tap = |program: &mut CanvasProgram, run: &mut dyn FnMut(&mut CanvasProgram, u32), key: usize| {
                program.state.deliver_key(key as u16, true).unwrap();
                run(program, 4);
                program.state.deliver_key(key as u16, false).unwrap();
                run(program, 4);
            };
            // Both canvases get their last press at the same time, so its colour is the same.
            for n in 0..(12 * 60 / 8) {
                if busy {
                    tap(&mut program, &mut run, n * 7919 % keys);
                } else {
                    run(&mut program, 8);
                }
            }
            run(&mut program, 12 * 60);
            tap(&mut program, &mut run, keys / 2);
            run(&mut program, 30);
            offscreen.read_rgb().iter().map(|p| ((p >> 16) & 0xFF).max((p >> 8) & 0xFF).max(p & 0xFF) > 80).collect::<Vec<bool>>()
        };
        let (quiet, after) = (last_press(false), last_press(true));
        let both = quiet.iter().zip(&after).filter(|(a, b)| **a && **b).count();
        let either = quiet.iter().zip(&after).filter(|(a, b)| **a || **b).count();
        let overlap = both as f32 / either.max(1) as f32;
        assert!(either > 0, "the press shows");
        assert!(overlap > 0.9, "the plume after a lot of presses covers {overlap:.3} of the same pixels as on a quiet canvas");
    }
}
