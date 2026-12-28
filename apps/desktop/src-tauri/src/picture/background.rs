//! A background's pixels: a running canvas, a picture or a video.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use glassdeck_convert::video;
use glassdeck_draw::render_size;
use glassdeck_gpu::offscreen::Offscreen;
use glassdeck_gpu::program::CanvasProgram;
use glassdeck_host::{HostSide, Services};
use glassdeck_key_layers::Options;
use glassdeck_mcp::LogKind;
use glassdeck_package::{Content, Deck, Kind, pack_folder};
use glassdeck_proto::BUILT_IN_BACKGROUND;
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;
use glassdeck_slang::Slang;
use image::RgbImage;

use super::log::Log;
use super::presses::KeyChange;
use super::request::Package;
use super::stack::Sheet;
use super::{Moment, Part, Studio};
use crate::backgrounds::{CANVAS_FILES, canvas_template};
use crate::canvas_preview::compile;
use crate::effect_preview::LAYOUT;
use crate::host_half::{HostStart, start_host, step_host};
use crate::library::{SourceFile, read_sources};

pub struct Background {
    id: String,
    shows: Shows,
    slang: Option<Slang>,
    log: Log,
}

enum Shows {
    Canvas(Box<Canvas>),
    Picture(RgbImage),
    Video { file: PathBuf, at: Duration },
}

impl Background {
    pub fn start(package: &Package, options: &Options, studio: &Studio) -> Result<Self> {
        let (id, log) = (package.id.to_string(), studio.log.clone());
        let deck = Rc::new(pack_folder(&package.folder, &studio.scratch.join("background.deck")).map_err(|e| package.unbuildable(&e))?);
        let fixed = |shows| Self { id: id.clone(), shows, slang: None, log: log.clone() };
        match &package.kind {
            Kind::Background(Content::Image { file }) => {
                let picture = image::open(package.folder.join(file)).with_context(|| format!("reading {file}")).map_err(|e| package.unbuildable(&e))?;
                Ok(fixed(Shows::Picture(picture.to_rgb8())))
            }
            Kind::Background(Content::Video { file, .. }) => {
                let file = package.folder.join(file);
                video::duration(&file).with_context(|| format!("reading {}", file.display())).map_err(|e| package.unbuildable(&e))?;
                Ok(fixed(Shows::Video { file, at: Duration::ZERO }))
            }
            _ => {
                let slang = Slang::load(studio.native).context("loading Slang")?;
                let shows = Shows::Canvas(Box::new(Canvas::of_package(&slang, package, &deck, options, studio)?));
                let mut background = Self { id, shows, slang: Some(slang), log };
                background.show_built_in_if_stopped(Duration::ZERO)?;
                Ok(background)
            }
        }
    }

    /// Glassdeck's own.
    pub fn built_in(studio: &Studio) -> Result<Self> {
        let slang = Slang::load(studio.native).context("loading Slang")?;
        let shows = Shows::Canvas(Box::new(Canvas::built_in(&slang, Duration::ZERO)?));
        Ok(Self { id: BUILT_IN_BACKGROUND.to_owned(), shows, slang: Some(slang), log: studio.log.clone() })
    }

    pub fn hears_keys(&self) -> bool {
        matches!(self.shows, Shows::Canvas(_))
    }

    pub fn sheet(&self) -> Result<Sheet> {
        let picture = match &self.shows {
            Shows::Canvas(canvas) => canvas.pixels()?,
            Shows::Picture(picture) => picture.clone(),
            Shows::Video { file, at } => video_frame(file, *at).with_context(|| format!("reading the video of {}", self.id))?,
        };
        Ok(Sheet::filled_with(picture))
    }

    /// The keyboard shows its own background once a canvas stops.
    fn show_built_in_if_stopped(&mut self, at: Duration) -> Result<()> {
        let Shows::Canvas(canvas) = &mut self.shows else { return Ok(()) };
        let Some(error) = canvas.stopped.take() else { return Ok(()) };
        self.log.error(&self.id, &error);
        let slang = self.slang.as_ref().context("a canvas is running without Slang")?;
        self.shows = Shows::Canvas(Box::new(Canvas::built_in(slang, at)?));
        Ok(())
    }
}

/// The video starts again when it ends.
fn video_frame(file: &std::path::Path, at: Duration) -> Result<RgbImage> {
    let seconds = at.as_secs_f64();
    let shown = video::duration(file)?.filter(|length| *length > 0.0).map_or(seconds, |length| seconds % length);
    let (w, h, rgb) = video::frame_at(file, shown)?;
    RgbImage::from_raw(w, h, rgb).ok_or_else(|| anyhow!("its frame isn't {w} x {h}"))
}

impl Part for Background {
    fn key(&mut self, change: KeyChange, _: Instant) -> Result<()> {
        if let Shows::Canvas(canvas) = &mut self.shows {
            canvas.try_to(|program| program.state.deliver_key(change.key as u16, change.down));
        }
        self.show_built_in_if_stopped(change.at)
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        match &mut self.shows {
            Shows::Picture(_) => {}
            Shows::Video { at, .. } => *at = moment.at,
            Shows::Canvas(canvas) => {
                let (id, log) = (self.id.as_str(), &self.log);
                canvas.step(moment, &|text| log.add(id, LogKind::Error, text))?;
            }
        }
        if matches!(&self.shows, Shows::Canvas(canvas) if canvas.stopped.is_some()) {
            self.show_built_in_if_stopped(moment.at)?;
            return self.step(moment);
        }
        Ok(())
    }
}

/// A canvas with both its halves, in a GL context of its own.
struct Canvas {
    /// None once `stopped`, or when it never started
    program: Option<CanvasProgram>,
    host: Option<HostSide>,
    /// Why it stopped
    stopped: Option<anyhow::Error>,
    offscreen: Offscreen,
    started_at: Duration,
    frame: Duration,
    next_frame: Duration,
}

impl Canvas {
    fn of_package(slang: &Slang, package: &Package, deck: &Rc<Deck>, options: &Options, studio: &Studio) -> Result<Self> {
        let files = read_sources(&package.folder, &CANVAS_FILES).map_err(|e| anyhow!("reading {}: {e:?}", package.folder.display()))?;
        let id = package.id.to_string();
        let print = studio.log.printer(&id);
        let mut canvas = Self::start(slang, &files, Some(Rc::clone(&print)), Duration::ZERO).map_err(|e| package.unbuildable(&e))?;
        let services = Services::silent();
        let start = HostStart { services: &services, message_limit: Some(MAX_SCRIPT_PAYLOAD_LEN), print, wake: None, options };
        canvas.host = start_host(deck, start).unwrap_or_else(|e| {
            studio.log.error(&id, &e.context("host.luau didn't start"));
            None
        });
        Ok(canvas)
    }

    fn built_in(slang: &Slang, started_at: Duration) -> Result<Self> {
        let canvas = Self::start(slang, &canvas_template(), None, started_at)?;
        match canvas.stopped {
            Some(error) => Err(error.context("starting Glassdeck's own background")),
            None => Ok(canvas),
        }
    }

    /// Fails for a shader that doesn't compile. One whose script stops at once is started, and stopped.
    fn start(slang: &Slang, files: &[SourceFile], print: Option<glassdeck_luau::Print>, started_at: Duration) -> Result<Self> {
        let files = compile(slang, files)?.files;
        let offscreen = Offscreen::new(render_size(files.canvas.scale))?;
        let frame = Duration::from_secs(1) / files.canvas.frame_rate.max(1);
        let (program, stopped) = match CanvasProgram::new(&offscreen.gl, files, print, LAYOUT) {
            Ok(program) => (Some(program), None),
            Err(error) => (None, Some(error)),
        };
        Ok(Self { program, host: None, stopped, offscreen, started_at, frame, next_frame: started_at })
    }

    /// Does `act`, which stops the canvas if it fails.
    fn try_to(&mut self, act: impl FnOnce(&mut CanvasProgram) -> Result<()>) {
        if let Some(program) = &mut self.program
            && let Err(error) = act(program)
        {
            self.stopped = Some(error);
            self.program = None;
        }
    }

    fn step(&mut self, moment: Moment, log: &dyn Fn(String)) -> Result<()> {
        self.offscreen.make_current()?;
        let mut host = self.host.take();
        self.try_to(|program| {
            program.state.run_due_timers(moment.now)?;
            step_host(&mut host, &program.state, log)
        });
        self.host = host;
        if moment.at < self.next_frame && !moment.last {
            return Ok(());
        }
        self.next_frame = (self.next_frame + self.frame).max(moment.at);
        let (framebuffer, size) = (self.offscreen.framebuffer(), self.offscreen.size());
        let seconds = moment.at.saturating_sub(self.started_at).as_secs_f32();
        if let Some(program) = &mut self.program
            && let Err(error) = program.draw(&self.offscreen.gl, framebuffer, size, seconds)
        {
            self.stopped = Some(error);
            self.program = None;
        }
        Ok(())
    }

    fn pixels(&self) -> Result<RgbImage> {
        self.offscreen.make_current()?;
        let (w, h) = self.offscreen.size();
        let rgb = self.offscreen.read_rgb().into_iter().flat_map(|pixel| {
            let [_, r, g, b] = pixel.to_be_bytes();
            [r, g, b]
        });
        RgbImage::from_raw(w, h, rgb.collect()).ok_or_else(|| anyhow!("the canvas's frame isn't {w} x {h}"))
    }
}
