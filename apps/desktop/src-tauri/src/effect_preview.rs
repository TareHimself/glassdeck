//! Key effects drawn on this PC as the keyboard draws them: glassdeck-gpu's key effect on the effect
//! layer's own pixels, painted by its GL shape painter in a hidden context. One thread owns the context
//! and the effect's Luau VM. Each frame goes out as a PNG of the part of the layer presses are on.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use glassdeck_gpu::key_effects::{AROUND_KEY, EFFECT_SCALE, KeyEffect, Presses, draw_presses};
use glassdeck_gpu::offscreen::Offscreen;
use glassdeck_gpu::widgets::ShapePainter;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_layout::{Layout, Variant};
use glassdeck_luau::Print;
use glassdeck_package::{PANEL, pack_folder};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::effects::{EffectEdit, NewEffect, create_effect, write_effect};
use crate::library::LibraryError;
use crate::preview::{PreviewRun, copy_folder};
use crate::script_errors::{ScriptError, located};

const FRAME: Duration = Duration::from_micros(16_667);
/// The layout the app shows, as the Overview's keys do
const LAYOUT: Variant = Variant::Ansi;
/// The key a still shows a press of, and how long it's been held
const STILL_KEY: &str = "J";
const STILL_AGE: Duration = Duration::from_millis(200);

/// Which effect to draw, as the frontend names it.
#[derive(Clone, Debug, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewedEffect {
    /// The ring
    BuiltIn,
    /// What a new effect starts as
    Starting,
    Saved { id: String },
    /// The editor's unsaved scripts and settings, over the effect's folder
    Edited { id: String, edit: EffectEdit },
}

/// A previewed effect, its folder found in the library.
pub enum EffectSource {
    BuiltIn,
    Starting,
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
    Stop,
    Still { source: EffectSource, reply: SyncSender<Result<Option<EffectPicture>, ScriptError>> },
}

pub struct EffectPreview(Mutex<Sender<Command>>);

impl EffectPreview {
    pub fn start(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("key effect preview".into())
            .spawn(move || run(&app, &rx))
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
}

/// The effect being previewed, and the presses it's drawing.
struct Running {
    run: PreviewRun,
    effect: KeyEffect,
    presses: Presses,
    screen: Screen,
    /// A frame has gone out since the last `Cleared`
    shown: bool,
}

/// Packs the effect's folder, with the editor's edit over it, in its own `slot` of `scratch`, and starts it.
fn start(scratch: &Path, slot: &str, source: EffectSource, print: Option<Print>) -> Result<KeyEffect> {
    let slot = scratch.join(slot);
    if slot.exists() {
        fs::remove_dir_all(&slot).with_context(|| format!("clearing {}", slot.display()))?;
    }
    let (folder, edit) = match source {
        EffectSource::BuiltIn => return Ok(KeyEffect::BuiltIn),
        EffectSource::Starting => {
            let made = create_effect(&slot.join("new"), NewEffect { title: "New effect".into(), id: "local.user.new".into() }).map_err(|e| anyhow!("{e:?}"))?;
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
    let deck = pack_folder(&copy, &slot.join("preview.deck"), None)?;
    drop(deck.write_board(&board, |_| unreachable!("it's a key effect"))?);
    KeyEffect::scripted(&board, LAYOUT, EFFECT_SCALE, print)
}

/// Key `key` of the layout, in panel pixels.
fn key_at(layout: &Layout, key: u16) -> Option<[u16; 4]> {
    let rect = layout.keys.get(usize::from(key))?;
    Some([rect.x, rect.y, rect.width, rect.height].map(|side| side.round() as u16))
}

fn still_key() -> u16 {
    let keymap = glassdeck_layout::keymap::Keymap::default_for(LAYOUT);
    let keys = Layout::new(LAYOUT).keys.len();
    let index = (0..keys).find(|&key| keymap.label(0, key) == STILL_KEY).expect("the layout has a J key");
    u16::try_from(index).expect("a layout has fewer than 65536 keys")
}

/// A press of the still key held `STILL_AGE`, cut to the key and its room around it.
fn still(canvas: &mut Canvas, mut effect: KeyEffect) -> Result<Option<EffectPicture>> {
    let layout = Layout::new(LAYOUT);
    let key = still_key();
    let at = key_at(&layout, key).expect("the still key is on the layout");
    let since = Instant::now();
    let mut presses = Presses::new(effect.lifetime());
    presses.down(key, at, since);
    let mut screen = Screen::new(layer_size());
    draw_presses(&mut effect, &mut presses, &mut screen, since + STILL_AGE, layer_size())?;
    let Some(drawn) = canvas.paint(&screen)? else { return Ok(None) };
    let [x, y, w, h] = at.map(|side| f32::from(side) * EFFECT_SCALE);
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

/// Moves every press on to `now`, and paints them.
fn frame(r: &mut Running, canvas: &mut Canvas, now: Instant) -> Result<Option<EffectPicture>> {
    for finished in r.presses.tick(now) {
        r.screen.remove(finished);
    }
    draw_presses(&mut r.effect, &mut r.presses, &mut r.screen, now, layer_size())?;
    canvas.paint(&r.screen)
}

fn emit(app: &AppHandle, run: PreviewRun, change: EffectPreviewChange) {
    if let Err(e) = (EffectPreviewUpdate { run, change }).emit(app) {
        eprintln!("error: sending a key effect preview update: {e}");
    }
}

fn run(app: &AppHandle, rx: &Receiver<Command>) {
    let scratch = std::env::temp_dir().join(format!("glassdeck-effect-preview-{}", std::process::id()));
    let layout = Layout::new(LAYOUT);
    let mut canvas: Option<Canvas> = None;
    let mut running: Option<Running> = None;
    let mut due = Instant::now();
    let send = |run: PreviewRun, change: EffectPreviewChange| emit(app, run, change);
    loop {
        let busy = running.as_ref().is_some_and(|r| !r.presses.is_empty());
        let command = if busy { rx.recv_timeout(due.saturating_duration_since(Instant::now())) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match command {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Command::Show { run, source }) => {
                running = None;
                let printer = app.clone();
                let print: Print = Rc::new(move |text| emit(&printer, run, EffectPreviewChange::Log { text }));
                match start(&scratch, "live", source, Some(print)).and_then(|effect| ready(&mut canvas).map(|_| effect)) {
                    Ok(effect) => {
                        let presses = Presses::new(effect.lifetime());
                        running = Some(Running { run, effect, presses, screen: Screen::new(layer_size()), shown: false });
                    }
                    Err(e) => send(run, EffectPreviewChange::Failed { error: failed(&e) }),
                }
                continue;
            }
            Ok(Command::Key { key, down: true }) => {
                let (Some(r), Some(at)) = (running.as_mut(), key_at(&layout, key)) else { continue };
                r.presses.down(key, at, Instant::now());
                due = Instant::now();
            }
            Ok(Command::Key { key, down: false }) => {
                if let Some(r) = running.as_mut() {
                    r.presses.up(key, Instant::now());
                }
                continue;
            }
            Ok(Command::Stop) => {
                running = None;
                continue;
            }
            Ok(Command::Still { source, reply }) => {
                let drawn = start(&scratch, "still", source, None).and_then(|effect| still(ready(&mut canvas)?, effect));
                drop(reply.send(drawn.map_err(|e| failed(&e))));
                continue;
            }
        }
        let (Some(r), Some(canvas)) = (running.as_mut(), canvas.as_mut()) else { continue };
        let now = Instant::now();
        if now < due {
            continue;
        }
        due = (due + FRAME).max(now);
        let stopped = match frame(r, canvas, now) {
            Ok(Some(picture)) => {
                r.shown = true;
                send(r.run, EffectPreviewChange::Frame { picture });
                false
            }
            Ok(None) if r.shown => {
                r.shown = false;
                send(r.run, EffectPreviewChange::Cleared);
                false
            }
            Ok(None) => false,
            Err(e) => {
                send(r.run, EffectPreviewChange::Failed { error: failed(&e) });
                true
            }
        };
        if stopped {
            running = None;
        }
    }
}

/// Premultiplied RGBA to a base64 PNG with straight alpha.
fn png_of(premultiplied: &[u8], width: u32, height: u32) -> Result<String> {
    let unpremultiply = |c: u8, a: u8| (u32::from(c) * 255).checked_div(u32::from(a)).map_or(0, |v| v.min(255) as u8);
    let rgba: Vec<u8> = premultiplied.chunks_exact(4).flat_map(|p| [unpremultiply(p[0], p[3]), unpremultiply(p[1], p[3]), unpremultiply(p[2], p[3]), p[3]]).collect();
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

    #[test]
    fn the_ring_draws_a_still_around_the_j_key() {
        let mut canvas = Canvas::new().unwrap();
        let picture = still(&mut canvas, KeyEffect::BuiltIn).unwrap().expect("the ring draws at 0.2 s");
        let [x, y, w, h] = key_at(&Layout::new(LAYOUT), still_key()).unwrap().map(|side| (f32::from(side) * EFFECT_SCALE) as u32);
        assert!(picture.x <= x && picture.y <= y && picture.x + picture.width >= x + w && picture.y + picture.height >= y + h, "{:?}", (picture.x, picture.y, picture.width, picture.height));
    }

    #[test]
    fn the_sample_sparkle_draws_its_sprites_in_a_still() {
        let scratch = std::env::temp_dir().join(format!("glassdeck-effect-still-{}", std::process::id()));
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../effects/sparkle");
        let effect = start(&scratch, "still", EffectSource::Folder { folder, edit: None }, None).unwrap();
        let picture = still(&mut Canvas::new().unwrap(), effect).unwrap().expect("the sparkle is showing at 0.2 s");
        assert!(picture.width > 0 && picture.height > 0);
        fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn a_new_effects_starting_script_draws_its_outlines_in_a_still() {
        let scratch = std::env::temp_dir().join(format!("glassdeck-effect-starting-{}", std::process::id()));
        let effect = start(&scratch, "still", EffectSource::Starting, None).unwrap();
        assert!(still(&mut Canvas::new().unwrap(), effect).unwrap().is_some(), "the outlines are showing at 0.2 s");
        fs::remove_dir_all(&scratch).unwrap();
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
