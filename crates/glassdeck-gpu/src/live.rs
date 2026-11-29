//! A canvas or image on the keyboard, drawn with our own driver if it's wanted and can be used, or else with
//! ARM's, which also takes over if ours fails.

use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glassdeck_package::{CanvasFiles, MaliCode, Package};

use crate::gpu::{Gpu, Target};
use crate::image::{ImageProgram, Picture};
use crate::mali_canvas::MaliCanvas;
use crate::mali_image;
use crate::program::GlCanvas;
use crate::state::CanvasState;
use crate::turn::Turn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Arms,
    Ours,
}

pub const OURS: &str = "our own driver";
pub const ARMS: &str = "ARM's driver";

enum Driver {
    Arms { canvas: GlCanvas, turn: Option<Turn> },
    Ours(&'static mut MaliCanvas),
}

impl Driver {
    fn arms(gpu: &Gpu, files: &CanvasFiles, size: (u32, u32), turned: bool) -> Result<Self> {
        let turn = if turned { Some(Turn::new(&gpu.gl, size)?) } else { None };
        Ok(Self::Arms { canvas: GlCanvas::new(&gpu.gl, files)?, turn })
    }
}

pub struct LiveCanvas {
    pub state: CanvasState,
    /// Kept so ARM's driver can take over
    files: CanvasFiles,
    targets: Vec<Target>,
    size: (u32, u32),
    turned: bool,
    /// `None` only while it draws, or once no driver can
    driver: Option<Driver>,
    /// For tests: our driver's next draw fails before it starts.
    failing: bool,
}

impl LiveCanvas {
    /// Draws `package`'s canvas into `targets`, which are all `size`. `turned`: the panel is mounted upside down.
    pub fn new(gpu: &Gpu, package: &Package, targets: Vec<Target>, size: (u32, u32), turned: bool, wanted: Wanted) -> Result<Self> {
        let files = CanvasFiles::read(package)?;
        let state = CanvasState::new(&files, None)?;
        let ours = match wanted {
            Wanted::Arms => None,
            Wanted::Ours => open_ours(package, &files, &targets, turned)
                .inspect_err(|e| eprintln!("error: our own GPU driver can't draw this canvas, so ARM's does: {e:#}"))
                .ok(),
        };
        let driver = match ours {
            Some(ours) => Driver::Ours(ours),
            None => Driver::arms(gpu, &files, size, turned)?,
        };
        Ok(Self { state, files, targets, size, turned, driver: Some(driver), failing: false })
    }

    /// For tests, so ARM's driver takes over without a GPU fault.
    pub fn fail_our_next_draw(&mut self) {
        self.failing = true;
    }

    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    pub fn driver(&self) -> &'static str {
        match &self.driver {
            Some(Driver::Arms { .. }) => ARMS,
            Some(Driver::Ours(_)) => OURS,
            None => "no driver",
        }
    }

    /// Draws a frame into target `index` if anything changed, and waits for the GPU, so the time returned
    /// is the frame's real cost. If our driver fails, `failed` runs before ARM's takes over.
    pub fn draw(&mut self, gpu: &Gpu, index: usize, seconds: f32, failed: impl FnOnce(&anyhow::Error)) -> Result<Option<Duration>> {
        let started = Instant::now();
        let Some(step) = self.state.step(seconds)? else { return Ok(None) };
        let values = self.state.inputs();
        let mut driver = self.driver.take().context("no driver can draw this canvas")?;
        if let Driver::Ours(ours) = driver {
            let drawn = if self.failing { fail() } else { ours.draw(index, step.clock, values) };
            match drawn {
                Ok(ours) => {
                    self.driver = Some(Driver::Ours(ours));
                    return Ok(Some(started.elapsed()));
                }
                Err(e) => {
                    eprintln!("error: our own GPU driver failed, so ARM's draws the canvas from now on: {e:#}");
                    failed(&e);
                    driver = Driver::arms(gpu, &self.files, self.size, self.turned)?;
                }
            }
        }
        if let Driver::Arms { canvas, turn } = &mut driver {
            let shown = self.targets.get(index).with_context(|| format!("there's no target {index}"))?.framebuffer;
            let into = turn.as_ref().map_or(shown, Turn::framebuffer);
            canvas.draw(&gpu.gl, into, self.size, &step, values)?;
            if let Some(turn) = turn {
                turn.onto(&gpu.gl, shown);
            }
        }
        self.driver = Some(driver);
        Ok(Some(started.elapsed()))
    }
}

/// Draws `picture` over all of `target`, waits for the GPU, and says which driver drew it. `turned`: the
/// panel is mounted upside down. If our driver fails, `failed` runs before ARM's takes over.
pub fn draw_image(
    gpu: &Gpu,
    picture: &Picture,
    target: &Target,
    turned: bool,
    wanted: Wanted,
    failed: impl FnOnce(&anyhow::Error),
) -> Result<&'static str> {
    if wanted == Wanted::Ours {
        match mali_image::draw(picture, (target.dma_buf.as_fd(), target.layout), turned) {
            Ok(()) => return Ok(OURS),
            Err(e) => {
                eprintln!("error: our own GPU driver can't draw this image, so ARM's does: {e:#}");
                failed(&e);
            }
        }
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
    Ok(ARMS)
}

fn fail() -> Result<&'static mut MaliCanvas> {
    bail!("a test made it fail")
}

fn open_ours(package: &Package, files: &CanvasFiles, targets: &[Target], turned: bool) -> Result<&'static mut MaliCanvas> {
    let code = MaliCode::read(package, &files.canvas)?.context("its package has no code for our driver")?;
    let buffers: Vec<_> = targets.iter().map(|target| (target.dma_buf.as_fd(), target.layout)).collect();
    MaliCanvas::open(&files.canvas, files.script.is_some(), &code, &buffers, turned)
}
