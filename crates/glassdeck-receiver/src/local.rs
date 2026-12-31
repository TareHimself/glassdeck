//! Backgrounds played on the keyboard itself, with no PC: video through our own decoder, canvases and images
//! through glassdeck-gpu.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, anyhow, bail};
use glassdeck_layout::Variant;
use glassdeck_package::{Content, Entry, Kind, Board};
use glassdeck_proto::compositor::KeyChange;
use glassdeck_proto::{Mode, StreamInfo};

use crate::mailbox::{Mailbox, ShownFrame, Timing};
use crate::mp4::{ReadAt, VideoTrack};
use crate::platform::{self, CanvasBackground, Decoder, ImageBackground, KeySink, Registrar};
use crate::playout::{PlayoutClock, steady_micros, wait_until_or_stopped};
use crate::script_log::PackageLog;

/// Local files need no network buffer, only enough lead for the decoder's first pictures.
const LOCAL_PLAYOUT_DELAY_US: u64 = 100_000;

/// Where key presses go for the background playing on the keyboard: its canvas's script, while it runs.
/// The key scanner's thread sends to it, so it doesn't wait on the director.
#[derive(Default)]
pub struct BackgroundKeys(Mutex<KeySink>);

impl BackgroundKeys {
    pub fn follow(&self, sink: KeySink) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = sink;
    }

    pub fn key(&self, change: KeyChange) -> Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).send_key(change)
    }
}

/// A background playing until stopped or failed.
pub enum LocalBackground {
    /// Decoded on its own thread
    Video { stop: Arc<AtomicBool>, thread: JoinHandle<()> },
    /// Drawn by glassdeck-gpu
    Canvas(CanvasBackground),
    /// Drawn once by glassdeck-gpu
    Image(ImageBackground),
}

impl LocalBackground {
    /// `background` was opened from `path`, which a renderer opens again in its own process. `stopped`
    /// runs if the background ends by itself, never after `stop`.
    pub fn start(
        path: &Path,
        background: Arc<Board>,
        registrar: Registrar,
        mailbox: Arc<Mailbox>,
        layout: Variant,
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        let entry = match &background.manifest().kind {
            Kind::Widget(_) => bail!("{} is a widget, not a background", background.id()),
            Kind::Effect(_) => bail!("{} is a key effect, not a background", background.id()),
            Kind::KeySet(_) => bail!("{} is a key set, not a background", background.id()),
            Kind::Controller(_) => bail!("{} is a controller, not a background", background.id()),
            Kind::Layer(_) => bail!("{} is a layer, not a background", background.id()),
            Kind::Background(Content::Video { file, .. }) => background.entry(file).context("the background's video is missing")?,
            Kind::Background(Content::Canvas(_)) => return CanvasBackground::start(path, registrar, mailbox, layout, log, stopped).map(Self::Canvas),
            Kind::Background(Content::Image { .. }) => return ImageBackground::start(path, registrar, mailbox, log, stopped).map(Self::Image),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&stop);
        let thread = thread::Builder::new().name("local background".into()).spawn(move || {
            let error = match play_video(&background, entry, &mailbox, &asked) {
                Ok(()) => anyhow!("the background stopped without being asked"),
                Err(e) => e,
            };
            if !asked.load(Ordering::Relaxed) {
                stopped(error);
            }
        })?;
        Ok(Self::Video { stop, thread })
    }

    /// Where keys go while it plays; only a canvas has a script to hear them.
    pub fn key_sink(&self) -> KeySink {
        match self {
            Self::Canvas(canvas) => canvas.key_sink(),
            #[cfg_attr(windows, expect(clippy::default_constructed_unit_structs, reason = "the keyboard's has fields"))]
            Self::Video { .. } | Self::Image(_) => KeySink::default(),
        }
    }

    /// What the host half sent; only a canvas has a script to take it.
    pub fn deliver(&self, payload: &[u8]) -> Result<()> {
        match self {
            Self::Canvas(canvas) => canvas.deliver(payload),
            Self::Video { .. } | Self::Image(_) => Ok(()),
        }
    }

    /// A message from the host half; only a canvas has a script to hear it.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        match self {
            Self::Canvas(canvas) => canvas.deliver_message(message, payload),
            Self::Video { .. } | Self::Image(_) => Ok(()),
        }
    }

    pub fn stop(self) {
        match self {
            Self::Video { stop, thread } => {
                stop.store(true, Ordering::Relaxed);
                if thread.join().is_err() {
                    eprintln!("error: the local background thread panicked");
                }
            }
            Self::Canvas(canvas) => canvas.stop(),
            Self::Image(image) => image.stop(),
        }
    }
}

struct BackgroundEntry<'a> {
    background: &'a Board,
    entry: Entry,
}

impl ReadAt for BackgroundEntry<'_> {
    fn len(&self) -> u64 {
        self.entry.len
    }

    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        let mut done = 0;
        while done < buf.len() {
            let n = self.background.read_range(self.entry, at + done as u64, &mut buf[done..])?;
            anyhow::ensure!(n > 0, "the background's video ends early");
            done += n;
        }
        Ok(())
    }
}

/// Loops the video forever; presentation times keep rising across loops so the decoder and clock never rewind.
fn play_video(background: &Board, entry: Entry, mailbox: &Mailbox, stop: &AtomicBool) -> Result<()> {
    platform::init_decoder_thread()?;
    let video = BackgroundEntry { background, entry };
    let track = VideoTrack::read(&video).context("reading the background's video")?;
    let info = StreamInfo { stream_id: 0, codec: track.codec, mode: Mode::Paced, width: track.width, height: track.height, background: false };
    let mut decoder = Decoder::new(&info)?;
    println!(
        "Local background {}: {:?} {}x{}, {} frames, {:.1} s via {}",
        background.id(),
        track.codec,
        track.width,
        track.height,
        track.samples.len(),
        track.duration_us as f64 / 1e6,
        decoder.name
    );

    let mut clock = None;
    let mut data = Vec::new();
    for lap in 0u64.. {
        for &sample in &track.samples {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            data.resize(sample.size as usize, 0);
            video.read_at(sample.offset, &mut data)?;
            let access_unit = track.access_unit(sample, &data)?;
            let pts_us = lap * track.duration_us + sample.pts_us;
            for picture in decoder.decode(&access_unit, pts_us)? {
                let clock = *clock.get_or_insert(PlayoutClock::start(picture.time_us, steady_micros(), LOCAL_PLAYOUT_DELAY_US));
                let late_us = wait_until_or_stopped(clock.due_us(picture.time_us), stop);
                mailbox.put(ShownFrame { picture: platform::decoded(picture), timing: Timing::Paced { late_us } });
            }
        }
    }
    unreachable!("laps never run out")
}
