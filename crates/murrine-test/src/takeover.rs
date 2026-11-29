//! Checks that a canvas starts with Murrine, and that ARM's takes over if ours fails, with the same
//! clock and inputs. It's off-screen, and the failure is made up, so there's no GPU fault. It's a run of
//! its own, as both drivers share its process, as they do in glassdeck-gpu.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::gpu::{BufferFormat, Gpu};
use glassdeck_gpu::live::{ARMS, LiveCanvas, MURRINE, Wanted};
use glassdeck_gpu::program::render_size;
use glassdeck_package::{CanvasFiles, MurrineCode, Package};
use glow::HasContext;

use crate::arm;
use crate::canvases::{FOLDER, verdict};
use crate::compare::{Differences, TOLERANCE};

/// Their scripts give the same inputs every time, and none has feedback, which starts again in a takeover.
/// Tesseract has the most inputs, a pass and a stack.
const CANVASES: [&str; 3] = ["gradient", "tesseract", "rain-on-glass"];
pub const BUFFERS: usize = 3;
const FRAMES: usize = 4;
/// The first frame ARM's driver draws
const FAILS_AT: usize = 2;
pub const START: f32 = 10.0;
pub const FRAME_SECONDS: f32 = 1.0 / 30.0;

pub fn run() -> Result<()> {
    let folder = Path::new(FOLDER);
    if !folder.is_dir() {
        println!("milestone 5, taking over: SKIPPED, as there's no {FOLDER}");
        return Ok(());
    }
    let gpu = Gpu::open()?;
    let mut failed = Vec::new();
    for name in CANVASES {
        let package = Package::open(&folder.join(format!("{name}.deck")))?;
        for turned in [false, true] {
            let passed = take_over(&gpu, &package, turned).with_context(|| format!("{name}, turned: {turned}"))?;
            println!("milestone 5, ARM's driver takes over {name}, turned {turned}: {}", verdict(passed));
            if !passed {
                failed.push(name);
            }
        }
    }
    start_without_code(&gpu)?;
    ensure!(failed.is_empty(), "not as expected: {}", failed.join(", "));
    Ok(())
}

/// Before the failure, our pictures must be close to ARM's. After it, they must be exactly the same.
fn take_over(gpu: &Gpu, package: &Package, turned: bool) -> Result<bool> {
    let mut ours = open(gpu, package, turned, Wanted::Murrine)?;
    let mut arms = open(gpu, package, turned, Wanted::Arms)?;
    ensure!((ours.driver(), arms.driver()) == (MURRINE, ARMS), "they're drawn with {} and {}", ours.driver(), arms.driver());
    let reader = Reader::new(gpu, render_size(CanvasFiles::read(package)?.canvas.scale))?;
    let mut passed = true;
    let (mut drawing, mut reading) = (Duration::ZERO, Duration::ZERO);
    for n in 0..FRAMES {
        if n == FAILS_AT {
            ours.fail_our_next_draw();
        }
        let seconds = START + n as f32 * FRAME_SECONDS;
        let index = n % BUFFERS;
        let mut pictures = Vec::new();
        let mut reported = false;
        for canvas in [&mut ours, &mut arms] {
            let started = Instant::now();
            ensure!(canvas.draw(gpu, index, seconds, |_| reported = true)?.is_some(), "frame {n} wasn't drawn");
            let drawn = Instant::now();
            pictures.push(reader.read(gpu, canvas.targets()[index].framebuffer)?);
            drawing += drawn - started;
            reading += drawn.elapsed();
        }
        ensure!(reported == (n == FAILS_AT), "frame {n}: whether a failure was reported: {reported}");
        let expected = if n < FAILS_AT { MURRINE } else { ARMS };
        ensure!(ours.driver() == expected, "frame {n} was drawn with {}, not {expected}", ours.driver());
        let found = Differences::between(&pictures[0], &pictures[1])?;
        let limit = if n < FAILS_AT { TOLERANCE } else { 0 };
        println!("frame {n}, {expected} and ARM's: {found}, allowed {limit}");
        passed &= found.largest <= limit;
    }
    println!("{} pictures: {drawing:?} drawing, {reading:?} reading (not a speed test)", FRAMES * 2);
    Ok(passed)
}

/// Reads display buffers through a copy in ordinary memory, as the CPU may read them slowly.
pub struct Reader {
    copy: glow::Framebuffer,
    size: (u32, u32),
}

impl Reader {
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Result<Self> {
        Ok(Self { copy: arm::target(&gpu.gl, size)?, size })
    }

    pub fn read(&self, gpu: &Gpu, shown: glow::Framebuffer) -> Result<Vec<u8>> {
        let (gl, width, height) = (&gpu.gl, self.size.0 as i32, self.size.1 as i32);
        // SAFETY: the context is current, and both framebuffers are its own, live and this size.
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(shown));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.copy));
            gl.blit_framebuffer(0, 0, width, height, 0, 0, width, height, glow::COLOR_BUFFER_BIT, glow::NEAREST);
        }
        arm::read_rgb(gl, self.copy, self.size)
    }
}

pub fn open(gpu: &Gpu, package: &Package, turned: bool, wanted: Wanted) -> Result<LiveCanvas> {
    let size = render_size(CanvasFiles::read(package)?.canvas.scale);
    let targets = (0..BUFFERS).map(|_| gpu.target(size.0, size.1, BufferFormat::Xrgb8888)).collect::<Result<Vec<_>>>()?;
    LiveCanvas::new(gpu, package, targets, size, turned, wanted)
}

/// A shared package has no GPU code, so ARM's driver must draw it from the start.
fn start_without_code(gpu: &Gpu) -> Result<()> {
    let package = Package::open(&Path::new(FOLDER).join("gradient.shared"))?;
    let canvas = CanvasFiles::read(&package)?.canvas;
    ensure!(MurrineCode::read(&package, &canvas)?.is_none(), "the shared package has GPU code");
    let mut live = open(gpu, &package, true, Wanted::Murrine)?;
    ensure!(live.driver() == ARMS, "it's drawn with {}", live.driver());
    ensure!(live.draw(gpu, 0, START, |_| ())?.is_some(), "it wasn't drawn");
    println!("milestone 5, ARM's driver draws a canvas with no GPU code: PASS");
    Ok(())
}
