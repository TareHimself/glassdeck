//! A canvas or image on the keyboard, drawn with the driver it's given. If that driver fails, so does
//! the canvas: nothing switches drivers.

use std::os::fd::{AsFd, BorrowedFd};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glassdeck_draw::gl::GlCanvas;
use glassdeck_package::{CanvasFiles, MurrineCode, Board};
use glassdeck_proto::compositor::BufferLayout;
use glow::HasContext;

use crate::gpu::{DisplayBuffer, Gpu, Target};
use crate::image::{ImageProgram, Picture};
use crate::murrine_canvas::MurrineCanvas;
use crate::murrine_image;
use crate::state::CanvasState;
use crate::turn::Turn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuDriver {
    Arms,
    Murrine,
}

pub const MURRINE: &str = "Murrine";
pub const ARMS: &str = "ARM's driver";

impl GpuDriver {
    pub fn name(self) -> &'static str {
        match self {
            Self::Arms => ARMS,
            Self::Murrine => MURRINE,
        }
    }
}

/// Where a canvas draws: buffers GL can draw into and read, for checks and comparisons, or compressed
/// ones for the display, which only Murrine draws into.
pub enum Buffers {
    Linear(Vec<Target>),
    Compressed(Vec<DisplayBuffer>),
}

impl Buffers {
    pub fn len(&self) -> usize {
        match self {
            Self::Linear(targets) => targets.len(),
            Self::Compressed(buffers) => buffers.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Each buffer's memory and layout
    pub fn shared(&self) -> Vec<(BorrowedFd<'_>, BufferLayout)> {
        match self {
            Self::Linear(targets) => targets.iter().map(|target| (target.dma_buf.as_fd(), target.layout)).collect(),
            Self::Compressed(buffers) => buffers.iter().map(|buffer| (buffer.dma_buf.as_fd(), buffer.layout)).collect(),
        }
    }
}

enum Driver {
    Arms { canvas: GlCanvas, turn: Option<Turn>, framebuffers: Vec<glow::Framebuffer> },
    Murrine(&'static mut MurrineCanvas),
}

pub struct LiveCanvas {
    pub state: CanvasState,
    buffers: Buffers,
    size: (u32, u32),
    /// `None` only while it draws, or after drawing failed
    driver: Option<Driver>,
}

impl LiveCanvas {
    /// Draws `package`'s canvas into `buffers`, which are all `size`, with `driver`. `turned`: the panel is
    /// mounted upside down. `layout` places the script's `script.keys`.
    pub fn new(gpu: &Gpu, package: &Board, buffers: Buffers, size: (u32, u32), turned: bool, driver: GpuDriver, layout: glassdeck_layout::Variant) -> Result<Self> {
        let files = CanvasFiles::read(package)?;
        let state = CanvasState::new(&files, None, layout)?;
        let driver = match (driver, &buffers) {
            (GpuDriver::Murrine, _) => {
                Driver::Murrine(open_murrine(package, &files, &buffers.shared(), turned).context("Murrine can't draw this canvas")?)
            }
            (GpuDriver::Arms, Buffers::Linear(targets)) => {
                let turn = if turned { Some(Turn::new(&gpu.gl, size)?) } else { None };
                let framebuffers = targets.iter().map(|target| target.framebuffer).collect();
                Driver::Arms { canvas: GlCanvas::new(&gpu.gl, &files)?, turn, framebuffers }
            }
            (GpuDriver::Arms, Buffers::Compressed(_)) => bail!("ARM's driver can't draw into compressed buffers"),
        };
        Ok(Self { state, buffers, size, driver: Some(driver) })
    }

    pub fn buffers(&self) -> &Buffers {
        &self.buffers
    }

    /// The buffers, for GL to read. Compressed ones can't be.
    pub fn targets(&self) -> Result<&[Target]> {
        match &self.buffers {
            Buffers::Linear(targets) => Ok(targets),
            Buffers::Compressed(_) => bail!("GL can't read compressed buffers"),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn driver(&self) -> &'static str {
        match &self.driver {
            Some(Driver::Arms { .. }) => ARMS,
            Some(Driver::Murrine(_)) => MURRINE,
            None => "no driver, as drawing failed",
        }
    }

    /// Draws a frame into target `index` if anything changed, and waits for the GPU, so the time returned
    /// is the frame's real cost.
    pub fn draw(&mut self, gpu: &Gpu, index: usize, seconds: f32) -> Result<Option<Duration>> {
        let started = Instant::now();
        let Some(step) = self.state.step(seconds)? else { return Ok(None) };
        let values = self.state.inputs();
        match self.driver.take().context("drawing this canvas failed before")? {
            Driver::Murrine(murrine) => {
                let murrine = murrine.draw(index, step.clock, values).context("Murrine drawing the canvas")?;
                self.driver = Some(Driver::Murrine(murrine));
            }
            Driver::Arms { mut canvas, turn, framebuffers } => {
                let shown = *framebuffers.get(index).with_context(|| format!("there's no target {index}"))?;
                let into = turn.as_ref().map_or(shown, Turn::framebuffer);
                canvas.draw(&gpu.gl, Some(into), self.size, &step, values)?;
                // SAFETY: the context is current.
                unsafe { gpu.gl.finish() };
                if let Some(turn) = &turn {
                    turn.onto(&gpu.gl, shown);
                }
                self.driver = Some(Driver::Arms { canvas, turn, framebuffers });
            }
        }
        Ok(Some(started.elapsed()))
    }
}

/// `picture` for the display: drawn once by Murrine into a compressed buffer. `turned`: the panel is
/// mounted upside down.
pub fn image_for_display(gpu: &Gpu, picture: &Picture, turned: bool) -> Result<DisplayBuffer> {
    let buffer = gpu.compressed(picture.width, picture.height)?;
    murrine_image::draw(picture, (buffer.dma_buf.as_fd(), buffer.layout), turned).context("Murrine drawing the image")?;
    Ok(buffer)
}

/// Draws `picture` over all of `target` with `driver`, and waits for the GPU. `turned`: the panel is
/// mounted upside down.
pub fn draw_image(gpu: &Gpu, picture: &Picture, target: &Target, turned: bool, driver: GpuDriver) -> Result<()> {
    if driver == GpuDriver::Murrine {
        return murrine_image::draw(picture, (target.dma_buf.as_fd(), target.layout), turned).context("Murrine drawing the image");
    }
    let size = (target.layout.width, target.layout.height);
    let program = ImageProgram::new(&gpu.gl, picture)?;
    if turned {
        let turn = Turn::new(&gpu.gl, size)?;
        program.draw(&gpu.gl, turn.framebuffer(), size);
        turn.onto(&gpu.gl, target.framebuffer);
    } else {
        program.draw(&gpu.gl, target.framebuffer, size);
    }
    program.delete(&gpu.gl);
    Ok(())
}

fn open_murrine(package: &Board, files: &CanvasFiles, buffers: &[(BorrowedFd, BufferLayout)], turned: bool) -> Result<&'static mut MurrineCanvas> {
    let code = MurrineCode::read(package, &files.canvas)?;
    MurrineCanvas::open(&files.canvas, files.script.is_some(), &code, buffers, turned)
}
