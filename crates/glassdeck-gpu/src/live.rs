//! A canvas or image on the keyboard, drawn with the driver it's given. If that driver fails, so does
//! the canvas: nothing switches drivers.

use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use glassdeck_package::{CanvasFiles, MurrineCode, Board};

use crate::gpu::{Gpu, Target};
use crate::image::{ImageProgram, Picture};
use crate::murrine_canvas::MurrineCanvas;
use crate::murrine_image;
use crate::program::GlCanvas;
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

enum Driver {
    Arms { canvas: GlCanvas, turn: Option<Turn> },
    Murrine(&'static mut MurrineCanvas),
}

pub struct LiveCanvas {
    pub state: CanvasState,
    targets: Vec<Target>,
    size: (u32, u32),
    /// `None` only while it draws, or after drawing failed
    driver: Option<Driver>,
}

impl LiveCanvas {
    /// Draws `package`'s canvas into `targets`, which are all `size`, with `driver`. `turned`: the panel is
    /// mounted upside down.
    pub fn new(gpu: &Gpu, package: &Board, targets: Vec<Target>, size: (u32, u32), turned: bool, driver: GpuDriver) -> Result<Self> {
        let files = CanvasFiles::read(package)?;
        let state = CanvasState::new(&files, None)?;
        let driver = match driver {
            GpuDriver::Murrine => Driver::Murrine(open_murrine(package, &files, &targets, turned).context("Murrine can't draw this canvas")?),
            GpuDriver::Arms => {
                let turn = if turned { Some(Turn::new(&gpu.gl, size)?) } else { None };
                Driver::Arms { canvas: GlCanvas::new(&gpu.gl, &files)?, turn }
            }
        };
        Ok(Self { state, targets, size, driver: Some(driver) })
    }

    pub fn targets(&self) -> &[Target] {
        &self.targets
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
            Driver::Arms { mut canvas, turn } => {
                let shown = self.targets.get(index).with_context(|| format!("there's no target {index}"))?.framebuffer;
                let into = turn.as_ref().map_or(shown, Turn::framebuffer);
                canvas.draw(&gpu.gl, into, self.size, &step, values)?;
                if let Some(turn) = &turn {
                    turn.onto(&gpu.gl, shown);
                }
                self.driver = Some(Driver::Arms { canvas, turn });
            }
        }
        Ok(Some(started.elapsed()))
    }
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
    Ok(())
}

fn open_murrine(package: &Board, files: &CanvasFiles, targets: &[Target], turned: bool) -> Result<&'static mut MurrineCanvas> {
    let code = MurrineCode::read(package, &files.canvas)?;
    let buffers: Vec<_> = targets.iter().map(|target| (target.dma_buf.as_fd(), target.layout)).collect();
    MurrineCanvas::open(&files.canvas, files.script.is_some(), &code, &buffers, turned)
}
