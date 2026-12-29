//! Draws what an AI asks to see, with no window. The packages run for real, in real time.

mod area;
mod background;
mod effect;
mod keys;
mod log;
mod presses;
mod request;
mod setup;
mod stack;
mod widget;

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use base64::Engine;
use glassdeck_mcp::{AboutPicture, Picture, PictureRequest, KeyboardPictureRequest, PressedKey};
use glassdeck_package::{Kind, WidgetSize};

use crate::check::Folders;
use crate::key_layers::in_own_folder;
use crate::projects::RunningApp;
use area::KeyArea;
use background::Background;
use effect::Effect;
use keys::KeySheet;
use log::Log;
use presses::{KeyChange, Press, changes};
use request::Package;
pub use setup::{changed_since_applied, left_out, not_shown};
use setup::Setup;
use stack::Sheet;
use widget::Widget;

const STEP: Duration = Duration::from_millis(16);
/// What a key effect is shown with when the AI names no keys
const EFFECT_KEY: &str = "J";

/// A moment of a run.
#[derive(Clone, Copy)]
struct Moment {
    now: Instant,
    /// Since the run started
    at: Duration,
    /// The picture is of this one
    last: bool,
}

/// What runs until the picture is taken. An error means there can't be a picture; a script that stops is
/// part of the picture instead.
trait Part {
    fn key(&mut self, change: KeyChange, now: Instant) -> Result<()>;
    fn step(&mut self, moment: Moment) -> Result<()>;
}

/// Where one picture's packages are built and run, and what they said.
struct Studio<'a> {
    scratch: &'a Path,
    native: &'a Path,
    log: Log,
    notes: Vec<String>,
}

/// An encoded picture, with its size.
struct Encoded {
    mime_type: &'static str,
    bytes: Vec<u8>,
    size: (u32, u32),
}

/// One package's picture.
pub fn picture(asked: &PictureRequest, folders: &Folders) -> Result<Picture> {
    let run_for = request::run_for(asked.seconds)?;
    let package = Package::find(&asked.target, &folders.library)?;
    if !matches!(package.kind, Kind::Widget(_)) && (asked.width.is_some() || asked.height.is_some()) {
        bail!("only a widget has a width and height to choose, and {} isn't one", package.id);
    }
    in_studio(folders, |studio| match package.kind {
        Kind::Widget(size) => widget_picture(&package, size, asked, run_for, studio),
        Kind::Background(_) => background_picture(&package, asked, run_for, studio),
        Kind::Effect(_) => effect_picture(&package, asked, run_for, studio),
        Kind::KeySet(_) => key_set_picture(&package, asked, run_for, studio),
        Kind::Controller(_) => bail!("{} is a controller, which draws nothing. A picture can be of a widget, a background, a key effect or a key set", package.id),
    })
}

/// The whole key area, or the part of it that the AI asks for.
pub fn keyboard_picture(asked: &KeyboardPictureRequest, folders: &Folders, app: &dyn RunningApp) -> Result<Picture> {
    let run_for = request::run_for(asked.seconds)?;
    let presses = keyboard_presses(&asked.keys, run_for)?;
    let area = setup::area(asked.area)?;
    let setup = Setup::find(asked, &folders.library, app)?;
    in_studio(folders, |studio| {
        let mut key_area = KeyArea::start(setup, studio)?;
        play(&mut key_area, &presses, run_for)?;
        key_area.sheet()?.cut(area).jpeg()
    })
}

/// Runs `draw` when no other picture is being drawn, as they share the graphics card. It gets its own
/// thread: reading a video sets up COM in a way that the Recycle Bin can't use on the same thread.
fn in_studio(folders: &Folders, draw: impl FnOnce(&mut Studio) -> Result<Encoded> + Send) -> Result<Picture> {
    static DRAWING: Mutex<()> = Mutex::new(());
    let _alone = DRAWING.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|threads| threads.spawn(|| draw_in_studio(folders, draw)).join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
}

fn draw_in_studio(folders: &Folders, draw: impl FnOnce(&mut Studio) -> Result<Encoded>) -> Result<Picture> {
    in_own_folder(&folders.scratch, |scratch| {
        let mut studio = Studio { scratch, native: &folders.native, log: Log::default(), notes: Vec::new() };
        let Encoded { mime_type, bytes, size: (width, height) } = draw(&mut studio)?;
        let (log, dropped) = studio.log.lines();
        if dropped > 0 {
            studio.notes.push(format!("the log is cut: {dropped} earlier lines are left out"));
        }
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        Ok(Picture { mime_type: mime_type.to_owned(), data, about: AboutPicture { width, height, notes: studio.notes, log } })
    })
}

fn widget_picture(package: &Package, size: WidgetSize, asked: &PictureRequest, run_for: Duration, studio: &mut Studio) -> Result<Encoded> {
    let size = request::widget_size(&package.id, size, asked.width, asked.height)?;
    let presses = keyboard_presses(asked.keys.as_deref().unwrap_or_default(), run_for)?;
    if !presses.is_empty() {
        studio.notes.push("a widget doesn't hear keys, so the ones given change nothing".to_owned());
    }
    let mut widget = Widget::start(package, size, &package.options(&asked.options)?, "widget", studio)?;
    play(&mut widget, &presses, run_for)?;
    let mut sheet = Sheet::dark(size.w, size.h);
    sheet.lay(&widget.layer(0, 0));
    sheet.png()
}

fn background_picture(package: &Package, asked: &PictureRequest, run_for: Duration, studio: &mut Studio) -> Result<Encoded> {
    let presses = keyboard_presses(asked.keys.as_deref().unwrap_or_default(), run_for)?;
    let mut background = Background::start(package, &package.options(&asked.options)?, studio)?;
    if !presses.is_empty() && !background.hears_keys() {
        studio.notes.push("a picture or video background doesn't hear keys, so the ones given change nothing".to_owned());
    }
    play(&mut background, &presses, run_for)?;
    background.sheet()?.jpeg()
}

fn effect_picture(package: &Package, asked: &PictureRequest, run_for: Duration, studio: &Studio) -> Result<Encoded> {
    let held = [PressedKey { key: EFFECT_KEY.to_owned(), down_at: 0.0, up_at: None }];
    let presses = keyboard_presses(asked.keys.as_deref().unwrap_or(&held), run_for)?;
    let mut effect = Effect::start(package, &package.options(&asked.options)?, studio)?;
    play(&mut effect, &presses, run_for)?;
    let mut sheet = Sheet::panel();
    sheet.lay_all(effect.layer().as_slice());
    sheet.lay_all(&keys::plain());
    sheet.jpeg()
}

fn key_set_picture(package: &Package, asked: &PictureRequest, run_for: Duration, studio: &Studio) -> Result<Encoded> {
    let mut keys = KeySheet::start(package, &asked.options, studio)?;
    let presses = request::presses(asked.keys.as_deref().unwrap_or_default(), run_for, |key| keys.find(key))?;
    play(&mut keys, &presses, run_for)?;
    let (w, h) = keys.size();
    let mut sheet = Sheet::dark(w, h);
    sheet.lay_all(&keys.layers());
    sheet.png()
}

fn keyboard_presses(asked: &[PressedKey], run_for: Duration) -> Result<Vec<Press>> {
    request::presses(asked, run_for, request::keyboard_key)
}

/// Runs `part` in real time, with `presses`, up to the moment of the picture.
fn play(part: &mut dyn Part, presses: &[Press], run_for: Duration) -> Result<()> {
    let mut changes = changes(presses).into_iter().peekable();
    let start = Instant::now();
    loop {
        let at = start.elapsed().min(run_for);
        while let Some(change) = changes.next_if(|change| change.at <= at) {
            part.key(change, start + change.at)?;
        }
        let last = at == run_for;
        part.step(Moment { now: start + at, at, last })?;
        if last {
            return Ok(());
        }
        std::thread::sleep(STEP.min(run_for.saturating_sub(start.elapsed())));
    }
}
