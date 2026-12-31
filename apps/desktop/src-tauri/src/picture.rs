//! Runs packages for an AI, with no window, and draws what it asks to see. They run for real, in real time.

mod area;
mod background;
mod effect;
pub mod host;
mod keys;
pub mod layer_scripts;
mod layered_keys;
pub mod log;
pub mod messages;
mod one_layer;
mod package;
mod presses;
pub mod request;
mod running_keys;
mod setup;
mod stack;
mod widget;

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Result, bail, ensure};
use base64::Engine;
use glassdeck_host::Internet;
use glassdeck_mcp::{AboutPicture, KeyboardPictureRequest, LogLine, Picture, PictureRequest, PressedKey, RunLog, RunRequest};
use glassdeck_package::{Content, Kind};

use crate::check::Folders;
use crate::key_layers::in_own_folder;
use crate::projects::RunningApp;
use area::KeyArea;
use log::Log;
use package::{Asked, run_package};
use presses::{KeyChange, Press, changes};
pub use layered_keys::{LayeredKeys, check_layers};
pub use request::Package;
pub use setup::{Chosen, Layers, alone, changed_since_applied, left_out, not_shown};
pub(crate) use setup::Shelf;
use setup::Setup;

pub const STEP: Duration = Duration::from_millis(16);

/// A moment of a run.
#[derive(Clone, Copy)]
struct Moment {
    now: Instant,
    /// Since the run started
    at: Duration,
    /// A picture is of this one
    last: bool,
}

/// What runs for a while. An error means that it can't run; a script that stops is part of the run instead.
trait Part {
    fn key(&mut self, change: KeyChange, now: Instant) -> Result<()>;
    fn step(&mut self, moment: Moment) -> Result<()>;
}

/// Where packages are built and run, and what they said.
pub struct Studio<'a> {
    pub scratch: &'a Path,
    pub library: &'a Path,
    native: &'a Path,
    pub internet: Internet,
    pub log: Log,
    pub notes: Vec<String>,
}

/// An encoded picture, with its size.
struct Encoded {
    mime_type: &'static str,
    bytes: Vec<u8>,
    size: (u32, u32),
}

/// What was done in the studio, and what the packages said.
pub struct Outcome<T> {
    pub made: T,
    pub log: Vec<LogLine>,
    pub notes: Vec<String>,
}

/// One package's picture.
pub fn picture(asked: &PictureRequest, folders: &Folders) -> Result<Picture> {
    let PictureRequest { target, width, height, options, keys, messages, seconds } = asked;
    let run_for = request::run_for(*seconds)?;
    let package = Package::find(target, &folders.library)?;
    ensure!(messages.is_empty() || matches!(package.kind, Kind::Layer(_)), "{} isn't a layer, and only a layer takes `messages`", package.id);
    let asked = Asked { width: *width, height: *height, options, keys: keys.as_deref(), messages, run_for };
    in_studio(folders, Internet::On, |studio| run_package(&package, &asked, studio)?.picture()).map(seen)
}

/// What one package's scripts say in a run.
pub fn run(asked: &RunRequest, folders: &Folders) -> Result<RunLog> {
    let RunRequest { target, width, height, options, keys, seconds, internet } = asked;
    let run_for = request::run_for(*seconds)?;
    let package = Package::find(target, &folders.library)?;
    if let Kind::Background(Content::Image { .. } | Content::Video { .. }) = package.kind {
        bail!("{} is a picture or a video, so it has no scripts to run. `picture` shows it", package.id);
    }
    let asked = Asked { width: *width, height: *height, options, keys: keys.as_deref(), messages: &[], run_for };
    let Outcome { made: (), log, notes } = in_studio(folders, internet_if(*internet), |studio| run_package(&package, &asked, studio).map(drop))?;
    Ok(RunLog { log, notes })
}

/// The whole key area, or the part of it that the AI asks for.
pub fn keyboard_picture(asked: &KeyboardPictureRequest, folders: &Folders, app: &dyn RunningApp) -> Result<Picture> {
    let run_for = request::run_for(asked.seconds)?;
    let presses = keyboard_presses(&asked.keys, run_for)?;
    let area = setup::area(asked.area)?;
    let setup = Setup::find(asked, &folders.library, app)?;
    let drawn = in_studio(folders, Internet::On, |studio| {
        let mut key_area = KeyArea::start(setup, studio)?;
        play(&mut key_area, &presses, run_for)?;
        key_area.sheet()?.cut(area).jpeg()
    });
    drawn.map(seen)
}

fn seen(Outcome { made: Encoded { mime_type, bytes, size: (width, height) }, log, notes }: Outcome<Encoded>) -> Picture {
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Picture { mime_type: mime_type.to_owned(), data, about: AboutPicture { width, height, notes, log } }
}

pub fn internet_if(asked: bool) -> Internet {
    if asked { Internet::On } else { Internet::Off }
}

/// Runs `work` when no other work is in a studio, as they share the graphics card. It gets its own
/// thread: reading a video sets up COM in a way that the Recycle Bin can't use on the same thread.
pub fn in_studio<T: Send>(folders: &Folders, internet: Internet, work: impl FnOnce(&mut Studio) -> Result<T> + Send) -> Result<Outcome<T>> {
    static WORKING: Mutex<()> = Mutex::new(());
    let _alone = WORKING.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|threads| threads.spawn(|| work_in_studio(folders, internet, work)).join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
}

fn work_in_studio<T>(folders: &Folders, internet: Internet, work: impl FnOnce(&mut Studio) -> Result<T>) -> Result<Outcome<T>> {
    in_own_folder(&folders.scratch, |scratch| {
        let mut studio = Studio { scratch, library: &folders.library, native: &folders.native, internet, log: Log::default(), notes: Vec::new() };
        let made = work(&mut studio)?;
        studio.notes.extend(studio.log.notes());
        let (log, dropped) = studio.log.lines();
        if dropped > 0 {
            studio.notes.push(format!("the log is cut: {dropped} earlier lines are left out"));
        }
        Ok(Outcome { made, log, notes: studio.notes })
    })
}

fn keyboard_presses(asked: &[PressedKey], run_for: Duration) -> Result<Vec<Press>> {
    request::presses(asked, run_for, request::keyboard_key)
}

/// Runs `part` in real time, with `presses`, for as long as `run_for`.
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
