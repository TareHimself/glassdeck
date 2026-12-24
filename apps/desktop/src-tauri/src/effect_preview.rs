//! Key effects drawn on this PC as the keyboard draws them, on the effect layer's own pixels, in a hidden
//! GL context: the ring and scripts as glassdeck-gpu's shapes, a shader as its GLSL ES, once for each
//! press. One thread owns the context and the effect's Luau VM. Each frame goes out as a PNG of the part
//! of the layer presses are on.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use glassdeck_gpu::key_effects::{AROUND_KEY, EFFECT_SCALE, KeyEffect, Lifetime, Presses, draw_presses, drawing_area, press_values, shader_lifetime};
use glassdeck_gpu::offscreen::Offscreen;
use glassdeck_draw::gl::{GlEffect, GlLayer, PressValues};
use glassdeck_draw::{Clock, Values};
use glassdeck_gpu::state::CanvasState;
use glassdeck_gpu::widgets::ShapePainter;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_layout::{Layout, Variant};
use glassdeck_host::{HostSide, Media, Services, Sources, Stores, Wake};
use glassdeck_luau::options::{Secrets, read_values};
use glassdeck_luau::{PackageResources, Print};
use glassdeck_proto::compositor::{MAX_SCRIPT_PAYLOAD_LEN, PanelRect};
use glassdeck_package::{Board, Deck, EffectArea, EffectProgram, EffectShaderFiles, PANEL, pack_folder};
use glassdeck_slang::compile::{Compilers, LoadWhenNeeded};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::effects::{EffectEdit, NewEffect, Program, create_effect, write_effect};
use crate::library::LibraryError;
use crate::preview::{PreviewRun, ShownRun, copy_folder};
use crate::script_errors::{ScriptError, located};

const FRAME: Duration = Duration::from_micros(16_667);
/// The layout the app shows, as the Overview's keys do
pub(crate) const LAYOUT: Variant = Variant::Ansi;
/// The key a still shows a press of, and how long it's been held
const STILL_KEY: &str = "J";
const STILL_AGE: Duration = Duration::from_millis(200);

/// Which effect to draw, as the frontend names it.
#[derive(Clone, Debug, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewedEffect {
    /// The ring
    BuiltIn,
    /// What a new effect of this kind starts as
    Starting { program: Program },
    Saved { id: String },
    /// The editor's unsaved scripts and settings, over the effect's folder
    Edited { id: String, edit: EffectEdit },
}

/// A previewed effect, its folder found in the library.
pub enum EffectSource {
    BuiltIn,
    Starting(Program),
    Folder { folder: PathBuf, edit: Option<EffectEdit> },
}

/// Part of the effect layer, `x` and `y` in its pixels, which are `EFFECT_SCALE` times the panel's.
#[derive(Clone, Debug, Serialize, Type)]
pub struct EffectPicture {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub png: String,
}

#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct EffectPreviewUpdate {
    pub run: PreviewRun,
    pub change: EffectPreviewChange,
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EffectPreviewChange {
    Frame { picture: EffectPicture },
    /// No press is drawing
    Cleared,
    /// What `keyboard.luau` printed
    Log { text: String },
    /// The effect didn't start, or stopped on an error; it draws nothing until it's shown again
    Failed { error: ScriptError },
}

/// Why a still couldn't be drawn.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StillError {
    Library { error: LibraryError },
    Failed { error: ScriptError },
}

pub enum Command {
    Show { run: PreviewRun, source: EffectSource },
    Key { key: u16, down: bool },
    Stop(PreviewRun),
    Still { source: EffectSource, reply: SyncSender<Result<Option<EffectPicture>, ScriptError>> },
    /// A `net` answer arrived for host.luau
    Answered,
}

pub struct EffectPreview(Mutex<Sender<Command>>);

impl EffectPreview {
    /// `native`: where Slang is, to compile shader effects.
    pub fn start(app: AppHandle, native: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let answered = tx.clone();
        let wake: Wake = Arc::new(move || drop(answered.send(Command::Answered)));
        std::thread::Builder::new()
            .name("key effect preview".into())
            .spawn(move || run(app, &rx, native, wake))
            .expect("starting the key effect preview thread");
        Self(Mutex::new(tx))
    }

    pub fn send(&self, command: Command) {
        let sent = self.0.lock().expect("the key effect preview sender isn't poisoned").send(command);
        if sent.is_err() {
            eprintln!("the key effect preview thread has stopped");
        }
    }
}

/// The effect layer's size in pixels.
pub fn layer_size() -> (u32, u32) {
    let scaled = |side: u16| (f32::from(side) * EFFECT_SCALE).round() as u32;
    (scaled(PANEL.0), scaled(PANEL.1))
}

/// The hidden context and what paints into it, made when the first effect is drawn.
struct Canvas {
    painter: ShapePainter,
    offscreen: Offscreen,
}

impl Canvas {
    fn new() -> Result<Self> {
        let offscreen = Offscreen::new(layer_size())?;
        let painter = ShapePainter::new(&offscreen.gl)?;
        Ok(Self { painter, offscreen })
    }

    /// Paints every press on `screen`, and gives the part of the layer they're on.
    fn paint(&mut self, screen: &Screen) -> Result<Option<EffectPicture>> {
        let scenes = screen.scenes();
        let Some(drawn) = scenes.iter().map(|scene| scene.clip).reduce(Rect::union) else { return Ok(None) };
        let framebuffer = Some(self.offscreen.framebuffer());
        self.painter.redraw(&self.offscreen.gl, &scenes, &[drawn], framebuffer, Rect::of_size(layer_size()), false)?;
        let png = png_of(&self.offscreen.read_rgba(drawn), drawn.w, drawn.h)?;
        Ok(Some(EffectPicture { x: drawn.x, y: drawn.y, width: drawn.w, height: drawn.h, png }))
    }

    /// Draws `program` once for each press in its area, over the part of the layer they're on cleared.
    fn paint_shader(&mut self, program: &GlEffect, presses: &[(Rect, PressValues)], clock: Clock, inputs: &Values) -> Result<Option<EffectPicture>> {
        let Some(part) = presses.iter().map(|(at, _)| *at).reduce(Rect::union) else { return Ok(None) };
        self.offscreen.clear(part);
        let layer = GlLayer { framebuffer: self.offscreen.framebuffer(), size: layer_size() };
        for (at, press) in presses {
            let area = [at.x, at.y, at.w, at.h].map(|side| side as i32);
            // SAFETY: the context is current on this thread, and the framebuffer is the offscreen's, `layer_size` big.
            unsafe { program.draw_press(&self.offscreen.gl, &layer, area, press, clock, inputs) }?;
        }
        let png = png_of(&self.offscreen.read_rgba(part), part.w, part.h)?;
        Ok(Some(EffectPicture { x: part.x, y: part.y, width: part.w, height: part.h, png }))
    }
}

/// What draws the previewed presses.
enum PreviewEffect {
    /// The ring, or a script: shapes, as the keyboard's painter draws them
    Shapes { effect: Box<KeyEffect>, screen: Screen },
    /// A shader, drawn once for each press
    Shader(Box<ShaderPreview>),
}

struct ShaderPreview {
    program: GlEffect,
    area: EffectArea,
    linger: f32,
    /// Its script and inputs, as for a canvas
    state: CanvasState,
    started: Instant,
    clock: Clock,
}

impl PreviewEffect {
    fn lifetime(&self) -> Lifetime {
        match self {
            Self::Shapes { effect, .. } => effect.lifetime(),
            Self::Shader(shader) => shader_lifetime(shader.linger),
        }
    }

    /// Moves every press on to `now`, and paints them.
    fn frame(&mut self, presses: &mut Presses, canvas: &mut Canvas, now: Instant) -> Result<Option<EffectPicture>> {
        let finished = presses.tick(now);
        match self {
            Self::Shapes { effect, screen } => {
                for layer in finished {
                    screen.remove(layer);
                }
                draw_presses(effect, presses, screen, now, layer_size(), EFFECT_SCALE)?;
                canvas.paint(screen)
            }
            Self::Shader(shader) => {
                if let Some(step) = shader.state.step(now.saturating_duration_since(shader.started).as_secs_f32())? {
                    shader.clock = step.clock;
                }
                let drawn: Vec<(Rect, PressValues)> = presses
                    .iter()
                    .filter_map(|(_, press)| drawing_area(shader.area, press, layer_size(), EFFECT_SCALE).map(|(at, _)| (at, press_values(press, now))))
                    .collect();
                canvas.paint_shader(&shader.program, &drawn, shader.clock, shader.state.inputs())
            }
        }
    }

    /// Options from the host half, for the effect's script.
    fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.deliver_options(payload),
            Self::Shader(shader) => shader.state.deliver_options(payload),
        }
    }

    /// A message from the host half, for the effect's script.
    fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.deliver_message(message, payload),
            Self::Shader(shader) => shader.state.deliver_message(message, payload),
        }
    }

    /// Key `key` went down or came up, for the effect's script.
    fn deliver_key(&self, key: u16, down: bool) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.deliver_key(key, down),
            Self::Shader(shader) => shader.state.deliver_key(key, down),
        }
    }

    fn run_due_timers(&self, now: Instant) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.run_due_timers(now),
            Self::Shader(shader) => shader.state.run_due_timers(now),
        }
    }

    fn next_timer(&self) -> Option<Instant> {
        match self {
            Self::Shapes { effect, .. } => effect.next_timer(),
            Self::Shader(shader) => shader.state.next_timer(),
        }
    }

    /// Lets go of what it made in the GL context.
    fn close(self, canvas: &Canvas) {
        if let Self::Shader(shader) = self {
            shader.program.delete(&canvas.offscreen.gl);
        }
    }
}

/// The effect being previewed, and the presses it's drawing.
struct Running {
    run: PreviewRun,
    effect: PreviewEffect,
    /// The effect's host.luau, run as glassdeckd runs it; `None` without one, or once it stops
    host: Option<HostSide>,
    presses: Presses,
    /// When the next frame is
    due: Instant,
    /// A frame has gone out since the last `Cleared`
    shown: bool,
}

impl Running {
    fn new(run: PreviewRun, effect: PreviewEffect, host: Option<HostSide>) -> Self {
        let presses = Presses::new(effect.lifetime());
        Self { run, effect, host, presses, due: Instant::now(), shown: false }
    }

    /// When one of its timers or a frame is due.
    fn next_wake(&self) -> Option<Instant> {
        let frame = (!self.presses.is_empty()).then_some(self.due);
        let host_timer = self.host.as_ref().and_then(HostSide::next_timer);
        [host_timer, self.effect.next_timer(), frame].into_iter().flatten().min()
    }

    /// Key `key` went down, `at` this place; its press is drawn at once.
    fn press(&mut self, key: u16, at: PanelRect) -> Result<()> {
        self.effect.deliver_key(key, true)?;
        let now = Instant::now();
        self.presses.down(key, at, now);
        self.due = now;
        Ok(())
    }

    fn release(&mut self, key: u16) -> Result<()> {
        self.effect.deliver_key(key, false)?;
        self.presses.up(key, Instant::now());
        Ok(())
    }

    /// Runs what's due in its scripts, then draws a frame if it's time for one. Gives what changed.
    fn step(&mut self, canvas: &mut Canvas, log: &dyn Fn(String)) -> Result<Option<EffectPreviewChange>> {
        self.effect.run_due_timers(Instant::now())?;
        step_host(&self.effect, &mut self.host, log)?;
        let now = Instant::now();
        if now < self.due {
            return Ok(None);
        }
        self.due = (self.due + FRAME).max(now);
        let picture = self.effect.frame(&mut self.presses, canvas, now)?;
        let was_shown = std::mem::replace(&mut self.shown, picture.is_some());
        Ok(match picture {
            Some(picture) => Some(EffectPreviewChange::Frame { picture }),
            None => was_shown.then_some(EffectPreviewChange::Cleared),
        })
    }
}

/// Makes the boards previews draw from: each in its own slot of a scratch folder, compiled when it's a
/// shader effect, with the compilers loaded the first time one is.
struct Boards {
    scratch: PathBuf,
    native: Option<PathBuf>,
    compilers: Option<Compilers>,
}

impl Boards {
    /// Packs the effect's folder, with the editor's edit over it, and makes its board. `None` for the ring.
    fn make(&mut self, slot: &str, source: EffectSource) -> Result<Option<PathBuf>> {
        let slot = self.scratch.join(slot);
        if slot.exists() {
            fs::remove_dir_all(&slot).with_context(|| format!("clearing {}", slot.display()))?;
        }
        let (folder, edit) = match source {
            EffectSource::BuiltIn => return Ok(None),
            EffectSource::Starting(program) => {
                let made = create_effect(&slot.join("new"), NewEffect { title: "New effect".into(), id: "local.user.new".into(), program }).map_err(|e| anyhow!("{e:?}"))?;
                (slot.join("new").join(made.id), None)
            }
            EffectSource::Folder { folder, edit } => (folder, edit),
        };
        let copy = slot.join("source");
        copy_folder(&folder, &copy)?;
        if let Some(edit) = edit {
            write_effect(&copy, edit).map_err(|e| anyhow!("{e:?}"))?;
        }
        let board = slot.join("preview.board");
        let deck = pack_folder(&copy, &slot.join("preview.deck"))?;
        drop(deck.write_board(&board, LoadWhenNeeded::new(|| self.compilers(), glassdeck_proto::RunsOn::Keyboard), glassdeck_package::BoardPictures::AsTheyAre)?);
        Ok(Some(board))
    }

    fn compilers(&mut self) -> Result<&Compilers> {
        if self.compilers.is_none() {
            let native = self.native.as_ref().context("Slang's native libraries aren't there, so a shader effect can't be compiled")?;
            self.compilers = Some(Compilers::load(native)?);
        }
        Ok(self.compilers.as_ref().expect("they were just loaded"))
    }
}

/// Starts the effect on `board`, or the ring without one.
fn open(board: Option<&Path>, canvas: &Canvas, print: Option<Print>) -> Result<PreviewEffect> {
    let Some(board) = board else { return Ok(PreviewEffect::Shapes { effect: Box::new(KeyEffect::BuiltIn), screen: Screen::new(layer_size()) }) };
    let package = Board::open(board)?;
    if package.manifest().effect().map(|details| details.program) != Some(EffectProgram::Shader) {
        drop(package);
        return Ok(PreviewEffect::Shapes { effect: Box::new(KeyEffect::scripted(board, LAYOUT, print, glassdeck_widget::built_in_font())?), screen: Screen::new(layer_size()) });
    }
    let files = EffectShaderFiles::read(&package)?;
    let program = GlEffect::new(&canvas.offscreen.gl, &files.fragment)?;
    let state = match CanvasState::for_effect(&files, print, LAYOUT) {
        Ok(state) => state,
        Err(e) => {
            program.delete(&canvas.offscreen.gl);
            return Err(e);
        }
    };
    let clock = Clock { seconds: 0.0, delta: 0.0, index: 0 };
    Ok(PreviewEffect::Shader(Box::new(ShaderPreview { program, area: files.details.area, linger: files.details.linger, state, started: Instant::now(), clock })))
}

/// Key `key` of the layout, in panel pixels.
fn key_at(layout: &Layout, key: u16) -> Option<PanelRect> {
    let rect = layout.keys.get(usize::from(key))?;
    Some(PanelRect::rounded(rect.x, rect.y, rect.width, rect.height))
}

fn still_key() -> u16 {
    let keymap = glassdeck_layout::keymap::Keymap::default_for(LAYOUT);
    let keys = Layout::new(LAYOUT).keys.len();
    let index = (0..keys).find(|&key| keymap.label(0, key) == STILL_KEY).expect("the layout has a J key");
    u16::try_from(index).expect("a layout has fewer than 65536 keys")
}

/// A press of the still key held `STILL_AGE`, cut to the key and its room around it.
fn still(canvas: &mut Canvas, effect: &mut PreviewEffect) -> Result<Option<EffectPicture>> {
    let layout = Layout::new(LAYOUT);
    let key = still_key();
    let at = key_at(&layout, key).expect("the still key is on the layout");
    let since = Instant::now();
    let mut presses = Presses::new(effect.lifetime());
    presses.down(key, at, since);
    let Some(drawn) = effect.frame(&mut presses, canvas, since + STILL_AGE)? else { return Ok(None) };
    let [x, y, w, h] = at.sides().map(|side| f32::from(side) * EFFECT_SCALE);
    let room = h * AROUND_KEY;
    let around = Rect { x: (x - room).max(0.0) as u32, y: (y - room).max(0.0) as u32, w: (w + 2.0 * room) as u32, h: (h + 2.0 * room) as u32 };
    let Some(part) = Rect { x: drawn.x, y: drawn.y, w: drawn.width, h: drawn.height }.intersection(around) else { return Ok(None) };
    let png = png_of(&canvas.offscreen.read_rgba(part), part.w, part.h)?;
    Ok(Some(EffectPicture { x: part.x, y: part.y, width: part.w, height: part.h, png }))
}

fn failed(e: &anyhow::Error) -> ScriptError {
    located(&format!("{e:#}"))
}

/// The hidden context, made the first time it's needed.
fn ready(canvas: &mut Option<Canvas>) -> Result<&mut Canvas> {
    if canvas.is_none() {
        *canvas = Some(Canvas::new()?);
    }
    Ok(canvas.as_mut().expect("it was just made"))
}

/// Starts the effect from `source`'s board in `slot`, with the `.deck` it was made from, which holds
/// its host half.
fn start(boards: &mut Boards, canvas: &mut Option<Canvas>, slot: &str, source: EffectSource, print: Option<Print>) -> Result<(PreviewEffect, Option<PathBuf>)> {
    let board = boards.make(slot, source)?;
    let effect = open(board.as_deref(), ready(canvas)?, print)?;
    Ok((effect, board.map(|board| board.with_extension("deck"))))
}

/// The effect's host half from its `.deck`, with its options at their defaults; `None` without one.
fn host_half(deck: &Path, services: &Services, wake: &Wake, print: Print) -> Result<Option<HostSide>> {
    let deck = Rc::new(Deck::open(deck)?);
    let sources = Sources {
        label: "host.luau".into(),
        options: deck.options_script()?,
        host: deck.host_script()?,
        resources: Some(PackageResources::of(&deck)),
        message_limit: Some(MAX_SCRIPT_PAYLOAD_LEN),
        print: Some(print),
        messages: deck.bridge_script()?,
        wake: Some(Arc::clone(wake)),
        package: None,
    };
    let Some(host) = HostSide::start(sources, services)? else { return Ok(None) };
    host.apply_options(&read_values("preview", host.first(), serde_json::Map::new().iter()), &Secrets::new(), None)?;
    Ok(Some(host))
}

/// Runs the host half's timers and answers, and carries what it and the effect's script send each other.
/// The host half stops on its own errors, which go to `log`; the effect's come back.
fn step_host(effect: &PreviewEffect, running_host: &mut Option<HostSide>, log: &dyn Fn(String)) -> Result<()> {
    let Some(host) = running_host else { return Ok(()) };
    if let Err(e) = host.run_timers(Instant::now()).and_then(|()| host.run_answers()) {
        log(format!("{e:#}; host.luau stopped"));
        *running_host = None;
        return Ok(());
    }
    if let Some(payload) = host.take_options() {
        effect.deliver_options(&payload)?;
    }
    for sent in host.take_messages() {
        effect.deliver_message(sent.message, &sent.payload)?;
    }
    Ok(())
}

fn emit(app: &AppHandle, run: PreviewRun, change: EffectPreviewChange) {
    if let Err(e) = (EffectPreviewUpdate { run, change }).emit(app) {
        eprintln!("error: sending a key effect preview update: {e}");
    }
}

fn run(app: AppHandle, rx: &Receiver<Command>, native: Option<PathBuf>, wake: Wake) {
    let mut preview = PreviewThread::new(app, native, wake);
    loop {
        match preview.next_command(rx) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) | Ok(Command::Answered) => preview.step(),
            Ok(Command::Show { run, source }) => preview.show(run, source),
            Ok(Command::Key { key, down: true }) => preview.press(key),
            Ok(Command::Key { key, down: false }) => preview.release(key),
            Ok(Command::Stop(run)) => {
                if preview.shown.stop(run) {
                    preview.stop();
                }
            }
            Ok(Command::Still { source, reply }) => drop(reply.send(preview.still(source).map_err(|e| failed(&e)))),
        }
    }
}

/// Starts and stops the one effect being previewed, and draws stills.
struct PreviewThread {
    app: AppHandle,
    services: Services,
    wake: Wake,
    boards: Boards,
    layout: Layout,
    canvas: Option<Canvas>,
    running: Option<Running>,
    shown: ShownRun,
}

impl PreviewThread {
    fn new(app: AppHandle, native: Option<PathBuf>, wake: Wake) -> Self {
        let scratch = std::env::temp_dir().join(format!("glassdeck-effect-preview-{}", std::process::id()));
        Self {
            app,
            services: Services::new(Media::nothing(), Stores::in_memory()),
            wake,
            boards: Boards { scratch, native, compilers: None },
            layout: Layout::new(LAYOUT),
            canvas: None,
            running: None,
            shown: ShownRun::default(),
        }
    }

    /// The next command, or a timeout when a timer or a frame is due first.
    fn next_command(&self, rx: &Receiver<Command>) -> Result<Command, RecvTimeoutError> {
        match self.running.as_ref().and_then(Running::next_wake) {
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        }
    }

    fn show(&mut self, run: PreviewRun, source: EffectSource) {
        if !self.shown.show(run) {
            return;
        }
        self.stop();
        let printer = self.app.clone();
        let print: Print = Rc::new(move |text| emit(&printer, run, EffectPreviewChange::Log { text }));
        match start(&mut self.boards, &mut self.canvas, "live", source, Some(Rc::clone(&print))) {
            Ok((effect, deck)) => {
                let host = deck.map(|deck| host_half(&deck, &self.services, &self.wake, print)).transpose().unwrap_or_else(|e| {
                    emit(&self.app, run, EffectPreviewChange::Log { text: format!("{e:#}; host.luau didn't start") });
                    None
                });
                self.running = Some(Running::new(run, effect, host.flatten()));
            }
            Err(e) => emit(&self.app, run, EffectPreviewChange::Failed { error: failed(&e) }),
        }
        self.step();
    }

    fn press(&mut self, key: u16) {
        let (Some(running), Some(at)) = (self.running.as_mut(), key_at(&self.layout, key)) else { return };
        match running.press(key, at) {
            Ok(()) => self.step(),
            Err(e) => self.fail(&e),
        }
    }

    fn release(&mut self, key: u16) {
        let Some(running) = self.running.as_mut() else { return };
        if let Err(e) = running.release(key) {
            self.fail(&e);
        }
    }

    fn still(&mut self, source: EffectSource) -> Result<Option<EffectPicture>> {
        let (mut effect, _) = start(&mut self.boards, &mut self.canvas, "still", source, None)?;
        let canvas = self.canvas.as_mut().expect("starting made it");
        let drawn = still(canvas, &mut effect);
        effect.close(canvas);
        drawn
    }

    /// Moves the running effect on, and tells the app what changed.
    fn step(&mut self) {
        let (Some(running), Some(canvas)) = (self.running.as_mut(), self.canvas.as_mut()) else { return };
        let (app, run) = (&self.app, running.run);
        let log = |text| emit(app, run, EffectPreviewChange::Log { text });
        match running.step(canvas, &log) {
            Ok(Some(change)) => emit(app, run, change),
            Ok(None) => {}
            Err(e) => self.fail(&e),
        }
    }

    /// Says why the running effect stopped, and stops it.
    fn fail(&mut self, e: &anyhow::Error) {
        if let Some(r) = &self.running {
            emit(&self.app, r.run, EffectPreviewChange::Failed { error: failed(e) });
        }
        self.stop();
    }

    /// Ends the preview that's running, if one is.
    fn stop(&mut self) {
        if let (Some(r), Some(canvas)) = (self.running.take(), &self.canvas) {
            r.effect.close(canvas);
        }
    }
}

/// Premultiplied RGBA to a base64 PNG with straight alpha.
fn png_of(premultiplied: &[u8], width: u32, height: u32) -> Result<String> {
    let unpremultiply = |c: u8, a: u8| (u32::from(c) * 255).checked_div(u32::from(a)).map_or(0, |v| v.min(255) as u8);
    let rgba: Vec<u8> = premultiplied.as_chunks::<4>().0.iter().flat_map(|p| [unpremultiply(p[0], p[3]), unpremultiply(p[1], p[3]), unpremultiply(p[2], p[3]), p[3]]).collect();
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
    use super::*;

    /// Slang's native libraries, as `glassdeck_slang`'s tests find them.
    fn native() -> PathBuf {
        crate::native::chosen_native_libraries().unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/native"))
    }

    /// A still of `source`, drawn as the app draws one.
    fn still_of(name: &str, source: EffectSource) -> Option<EffectPicture> {
        let scratch = std::env::temp_dir().join(format!("glassdeck-effect-{name}-{}", std::process::id()));
        let mut boards = Boards { scratch: scratch.clone(), native: Some(native()), compilers: None };
        let mut canvas = None;
        let (mut effect, _) = start(&mut boards, &mut canvas, "still", source, None).unwrap();
        let canvas = canvas.as_mut().expect("starting made it");
        let picture = still(canvas, &mut effect).unwrap();
        effect.close(canvas);
        if scratch.exists() {
            fs::remove_dir_all(&scratch).unwrap();
        }
        picture
    }

    #[test]
    fn the_preview_runs_the_effects_host_half_and_its_script_hears_it() {
        let scratch = std::env::temp_dir().join(format!("glassdeck-effect-host-{}", std::process::id()));
        let folder = scratch.join("effect.local.user.level");
        fs::create_dir_all(&folder).unwrap();
        let manifest = format!(
            r#"{{ "format": 1, "api": "{}", "id": "local.user.level", "title": "Level", "version": "1.0.0", "type": "effect", "details": {{ "format": 1, "program": "script", "area": "key", "linger": 0.5 }} }}"#,
            glassdeck_package::API
        );
        let keyboard = "local heard = false
bridge.on_level(function(level) heard = level.value == 3 end)
script.on_draw_press(function(ui, press)
    if heard then ui:rect({ offset = press.key.center, pivot = 0.5, size = press.key.size, fill = color.hex('#ffffff') }) end
end)
";
        let files = [
            ("manifest.json", manifest.as_str()),
            ("keyboard.luau", keyboard),
            ("bridge.luau", "export type level = KeyboardState<{ value: number }>\n"),
            ("host.luau", "keyboard.bridge.level({ value = 3 })"),
        ];
        for (name, text) in files {
            fs::write(folder.join(name), text).unwrap();
        }
        let mut boards = Boards { scratch: scratch.join("boards"), native: None, compilers: None };
        let mut canvas = None;
        let source = EffectSource::Folder { folder: folder.clone(), edit: None };
        let (mut effect, deck) = start(&mut boards, &mut canvas, "host", source, None).unwrap();
        let services = Services::new(Media::nothing(), Stores::in_memory());
        let wake: Wake = Arc::new(|| {});
        let mut host = host_half(&deck.unwrap(), &services, &wake, Rc::new(|_| {})).unwrap();
        assert!(host.is_some(), "the effect has a host half");
        let canvas = canvas.as_mut().expect("starting made it");
        let drawn = |canvas: &mut Canvas, effect: &mut PreviewEffect| opaque_pixels(&still(canvas, effect).unwrap().expect("a press always has an area"));
        assert_eq!(drawn(canvas, &mut effect), 0, "nothing is drawn until the host half is heard");
        step_host(&effect, &mut host, &|text| panic!("{text}")).unwrap();
        assert!(drawn(canvas, &mut effect) > 100, "the script heard its host half and drew its key");
        effect.close(canvas);
        fs::remove_dir_all(&scratch).unwrap();
    }

    fn sample(name: &str) -> EffectSource {
        EffectSource::Folder { folder: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content/effects").join(name), edit: None }
    }

    #[test]
    fn the_ring_draws_a_still_around_the_j_key() {
        let picture = still_of("ring", EffectSource::BuiltIn).expect("the ring draws at 0.2 s");
        let [x, y, w, h] = key_at(&Layout::new(LAYOUT), still_key()).unwrap().sides().map(|side| (f32::from(side) * EFFECT_SCALE) as u32);
        assert!(picture.x <= x && picture.y <= y && picture.x + picture.width >= x + w && picture.y + picture.height >= y + h, "{:?}", (picture.x, picture.y, picture.width, picture.height));
    }

    #[test]
    fn the_sample_sparkle_draws_its_sprites_in_a_still() {
        let picture = still_of("sparkle", sample("sparkle")).expect("the sparkle is showing at 0.2 s");
        assert!(picture.width > 0 && picture.height > 0);
    }

    #[test]
    fn a_new_effects_starting_script_draws_its_outlines_in_a_still() {
        assert!(still_of("starting", EffectSource::Starting(Program::Script)).is_some(), "the outlines are showing at 0.2 s");
    }

    /// The ring a new shader effect starts as compiles, and draws.
    #[test]
    fn a_new_shader_effects_ring_draws_in_a_still() {
        assert!(still_of("starting-shader", EffectSource::Starting(Program::Shader)).is_some(), "the ring is showing at 0.2 s");
    }

    /// Compiled by Slang and drawn by GL, as the app's preview does.
    fn rgba_of(picture: &EffectPicture) -> Vec<u8> {
        let bytes = base64::engine::general_purpose::STANDARD.decode(&picture.png).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        pixels
    }

    fn opaque_pixels(picture: &EffectPicture) -> usize {
        rgba_of(picture).as_chunks::<4>().0.iter().filter(|[.., a]| *a > 64).count()
    }

    #[test]
    fn the_sample_hue_clock_draws_its_outline_in_a_still() {
        let picture = still_of("hue-clock", sample("hue-clock")).expect("a press always has an area");
        assert!(opaque_pixels(&picture) > 50, "the outline is showing at 0.2 s");
    }

    #[test]
    fn the_sample_ripple_shader_draws_its_rings_in_a_still() {
        let picture = still_of("ripple", sample("ripple")).expect("a press always has an area");
        let pixels = rgba_of(&picture);
        let teal = pixels.as_chunks::<4>().0.iter().filter(|[r, g, b, a]| *a > 64 && b > r && g > r).count();
        assert!(teal > 50, "the rings are teal and showing at 0.2 s: {teal} pixels");
    }

    #[test]
    fn straight_alpha_comes_back_from_premultiplied() {
        let png = png_of(&[64, 0, 0, 128, 0, 0, 0, 0], 2, 1).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(png).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(pixels, [127, 0, 0, 128, 0, 0, 0, 0]);
    }
}
