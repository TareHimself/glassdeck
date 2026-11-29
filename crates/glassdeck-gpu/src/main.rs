//! glassdeck-gpu: the keyboard's own GPU renderer. It draws the built-in canvas, shown whenever
//! nothing else owns the screen, a canvas background, or an image background, into buffers it hands
//! the receiver's compositor.

#[cfg(target_os = "linux")]
mod compositor;

use clap::Parser;

#[derive(Parser)]
#[command(about = "The keyboard's GPU renderer: draws the built-in canvas or a canvas background for the receiver")]
struct Cli {
    /// The receiver's compositor socket, which it passes when it starts us
    #[arg(long)]
    compositor_fd: Option<i32>,
    /// Draw this canvas background (.deck) instead of the built-in gradient
    #[arg(long, conflicts_with = "image")]
    canvas: Option<std::path::PathBuf>,
    /// Show this image background (.deck): drawn once, then left on screen
    #[arg(long)]
    image: Option<std::path::PathBuf>,
    /// Draw this many frames with no receiver, then print what they cost
    #[arg(long)]
    bench: Option<u32>,
    /// Draw one frame at 10 s and write it here as raw RGBA, to compare canvases
    #[arg(long)]
    snapshot: Option<std::path::PathBuf>,
    /// Which driver draws a canvas on the keyboard's GPU
    #[arg(long, value_enum, default_value_t = CanvasDriver::Gl)]
    canvas_driver: CanvasDriver,
    /// How the panel is mounted; on Flux's keyboard it's turned, and the video plane can't turn
    #[arg(long, value_enum, default_value_t = PanelRotation::Upright)]
    panel_rotation: PanelRotation,
}

/// Which driver draws a canvas on the keyboard's GPU.
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum CanvasDriver {
    /// ARM's
    Gl,
    /// Our own, or ARM's if ours can't or fails
    Mali,
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum PanelRotation {
    #[value(name = "0")]
    Upright,
    #[value(name = "180")]
    Turned180,
}

/// On the PC only --snapshot works, through the same shader and script the keyboard runs.
#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::Context;
    use glassdeck_package::{CanvasFiles, Package};
    use glassdeck_gpu::offscreen::Offscreen;
    use glassdeck_gpu::program::CanvasProgram;

    let cli = Cli::parse();
    let path = cli.snapshot.context("on the PC, glassdeck-gpu only takes --snapshot")?;
    if let Some(image) = &cli.image {
        use glassdeck_gpu::image::{ImageProgram, Picture};
        let picture = Picture::read(&Package::open(image)?)?;
        let size = (picture.width, picture.height);
        let offscreen = Offscreen::new(size)?;
        ImageProgram::new(&offscreen.gl, &picture)?.draw(&offscreen.gl, offscreen.framebuffer(), size);
        let rgba: Vec<u8> = offscreen.read_rgb().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
        return std::fs::write(&path, rgba).with_context(|| format!("writing {}", path.display()));
    }
    let files = match &cli.canvas {
        Some(canvas) => CanvasFiles::read(&Package::open(canvas)?)?,
        None => glassdeck_gpu::built_in()?,
    };
    let size = glassdeck_gpu::program::render_size(files.canvas.scale);
    let offscreen = Offscreen::new(size)?;
    println!("glassdeck-gpu: {} at {}x{}", offscreen.renderer_name(), size.0, size.1);
    let mut canvas = CanvasProgram::new(&offscreen.gl, files, None)?;
    canvas.draw(&offscreen.gl, offscreen.framebuffer(), size, 10.0)?;
    // Fragment row 0 first, as the keyboard's snapshots come out of glReadPixels, so the two compare directly.
    let rgba: Vec<u8> = offscreen.read_rgb().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
    std::fs::write(&path, rgba).with_context(|| format!("writing {}", path.display()))
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux::run(Cli::parse())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::AsFd;
    use std::thread;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};
    use glassdeck_package::{Content, Kind, Package};
    use glassdeck_proto::compositor::FromCompositor;

    use super::{CanvasDriver, Cli, PanelRotation};
    use crate::compositor::{Compositor, Received};
    use glassdeck_gpu::turn::Turn;
    use glassdeck_gpu::gpu::{BufferFormat, Gpu, Target};
    use glassdeck_gpu::live::{LiveCanvas, Wanted};

    /// One on screen, one waiting for the flip, one being drawn.
    const BUFFERS: usize = 3;
    const STATS_EVERY: Duration = Duration::from_secs(5);

    pub fn run(cli: Cli) -> Result<()> {
        let gpu = Gpu::open()?;
        if let Some(path) = &cli.image {
            let fd = cli.compositor_fd.context("an image background needs --compositor-fd (from the receiver)")?;
            // SAFETY: the receiver hands us this socket at this number and nothing else owns it.
            let compositor = unsafe { Compositor::from_fd(fd) };
            return show_image(&gpu, &compositor, path, cli.panel_rotation);
        }
        let package = match &cli.canvas {
            Some(path) => Package::open(path).with_context(|| format!("opening the canvas {}", path.display()))?,
            None => glassdeck_gpu::built_in_package()?,
        };
        let Kind::Background(Content::Canvas(details)) = &package.manifest().kind else { bail!("{} isn't a canvas", package.id()) };
        let fps = details.frame_rate;
        let size = glassdeck_gpu::program::render_size(details.scale);
        let targets = (0..BUFFERS).map(|_| gpu.target(size.0, size.1, BufferFormat::Xrgb8888)).collect::<Result<Vec<_>>>()?;
        let modifier = targets[0].layout.modifier;
        // Only a canvas on the display is turned.
        let turned = cli.compositor_fd.is_some() && cli.panel_rotation == PanelRotation::Turned180;
        let wanted = match cli.canvas_driver {
            CanvasDriver::Gl => Wanted::Arms,
            CanvasDriver::Mali => Wanted::Ours,
        };
        let mut canvas = LiveCanvas::new(&gpu, &package, targets, size, turned, wanted)?;
        println!("glassdeck-gpu: {} at {}x{}, modifier {modifier:#x}, drawn with {}", gpu.renderer_name(), size.0, size.1, canvas.driver());
        if let Some(path) = &cli.snapshot {
            return snapshot(&gpu, &mut canvas, path);
        }
        match (cli.compositor_fd, cli.bench) {
            (Some(fd), None) => {
                // SAFETY: the receiver hands us this socket at this number and nothing else owns it.
                let compositor = unsafe { Compositor::from_fd(fd) };
                present(&gpu, &mut canvas, &compositor, fps)
            }
            (None, Some(frames)) => bench(&gpu, &mut canvas, frames),
            _ => bail!("give either --compositor-fd (from the receiver) or --bench"),
        }
    }

    fn turn(gpu: &Gpu, size: (u32, u32), rotation: PanelRotation) -> Result<Option<Turn>> {
        match rotation {
            PanelRotation::Upright => Ok(None),
            PanelRotation::Turned180 => Turn::new(&gpu.gl, size).map(Some),
        }
    }

    fn size_of(target: &Target) -> (u32, u32) {
        (target.layout.width, target.layout.height)
    }

    fn present(gpu: &Gpu, canvas: &mut LiveCanvas, compositor: &Compositor, fps: u32) -> Result<()> {
        let ids = canvas.targets().iter().map(|t| compositor.register(t.dma_buf.as_fd(), t.layout)).collect::<Result<Vec<_>>>()?;
        let mut free: Vec<usize> = (0..ids.len()).collect();
        let period = Duration::from_secs_f64(1.0 / f64::from(fps));
        let started = Instant::now();
        let mut due = started;
        let mut stats = Stats::new();
        loop {
            let wait = free.is_empty();
            match compositor.receive(wait)? {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(id)) => {
                    let index = ids.iter().position(|&known| known == id).context("released a buffer we never registered")?;
                    free.push(index);
                    continue;
                }
                Received::Message(FromCompositor::Data(payload)) => {
                    canvas.state.deliver_options(&payload)?;
                    continue;
                }
                Received::Message(FromCompositor::ScriptMessage { message, payload, .. }) => {
                    canvas.state.deliver_message(message, &payload)?;
                    continue;
                }
                Received::Message(other) => bail!("the receiver sent {other:?} outside registration"),
                Received::Nothing => {}
            }
            let now = Instant::now();
            if due > now {
                thread::sleep(due - now);
            }
            due = (due + period).max(Instant::now());
            let index = free.pop().expect("a free buffer, waited for above");
            let before = canvas.driver();
            let drawn = canvas.draw(gpu, index, started.elapsed().as_secs_f32())?;
            if canvas.driver() != before {
                // Its times shouldn't be mixed with the other driver's.
                stats = Stats::new();
            }
            for sent in canvas.state.take_messages() {
                compositor.send_script_message(sent.message, sent.payload)?;
            }
            match drawn {
                Some(took) => {
                    stats.add(took, canvas, index);
                    compositor.present(ids[index])?;
                }
                None => free.push(index),
            }
        }
    }

    /// Draws the picture once into one buffer and presents it; the compositor keeps showing it, so all
    /// that's left is to answer until the receiver closes the socket.
    fn show_image(gpu: &Gpu, compositor: &Compositor, path: &std::path::Path, rotation: PanelRotation) -> Result<()> {
        use glassdeck_gpu::image::{ImageProgram, Picture};
        let picture = Picture::read(&Package::open(path)?).with_context(|| format!("opening the image {}", path.display()))?;
        let target = gpu.target(picture.width, picture.height, BufferFormat::Xrgb8888)?;
        let turn = turn(gpu, size_of(&target), rotation)?;
        let into = turn.as_ref().map_or(target.framebuffer, Turn::framebuffer);
        ImageProgram::new(&gpu.gl, &picture)?.draw(&gpu.gl, into, size_of(&target));
        if let Some(turn) = &turn {
            turn.onto(&gpu.gl, target.framebuffer);
        }
        let id = compositor.register(target.dma_buf.as_fd(), target.layout)?;
        compositor.present(id)?;
        println!("glassdeck-gpu: image {}x{} shown", picture.width, picture.height);
        loop {
            match compositor.receive(true)? {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(_) | FromCompositor::Data(_) | FromCompositor::ScriptMessage { .. }) | Received::Nothing => {}
                Received::Message(other) => bail!("the receiver sent {other:?} outside registration"),
            }
        }
    }

    fn bench(gpu: &Gpu, canvas: &mut LiveCanvas, frames: u32) -> Result<()> {
        let mut stats = Stats::new();
        let started = Instant::now();
        for frame in 0..frames {
            let index = frame as usize % canvas.targets().len();
            if let Some(took) = canvas.draw(gpu, index, started.elapsed().as_secs_f32())? {
                stats.add(took, canvas, index);
            }
        }
        stats.print();
        Ok(())
    }

    fn snapshot(gpu: &Gpu, canvas: &mut LiveCanvas, path: &std::path::Path) -> Result<()> {
        use glow::HasContext;
        canvas.draw(gpu, 0, 10.0)?;
        let target = &canvas.targets()[0];
        let (w, h) = (target.layout.width, target.layout.height);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        // SAFETY: the context is current and the target was just drawn.
        unsafe {
            gpu.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            let into = glow::PixelPackData::Slice(Some(&mut pixels));
            gpu.gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, into);
        }
        std::fs::write(path, pixels).with_context(|| format!("writing {}", path.display()))
    }

    struct Stats {
        since: Instant,
        frames: u32,
        total: Duration,
        worst: Duration,
        size: (u32, u32),
        driver: &'static str,
    }

    impl Stats {
        fn new() -> Self {
            Self { since: Instant::now(), frames: 0, total: Duration::ZERO, worst: Duration::ZERO, size: (0, 0), driver: "no driver" }
        }

        /// Prints and starts over every `STATS_EVERY`.
        fn add(&mut self, took: Duration, canvas: &LiveCanvas, index: usize) {
            self.frames += 1;
            self.total += took;
            self.worst = self.worst.max(took);
            self.size = size_of(&canvas.targets()[index]);
            self.driver = canvas.driver();
            if self.since.elapsed() >= STATS_EVERY {
                self.print();
                *self = Self::new();
            }
        }

        fn print(&self) {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            println!(
                "canvas with {}: {:.1} fps, draw {:.2} ms avg, {:.2} max at {}x{}",
                self.driver,
                f64::from(self.frames) / self.since.elapsed().as_secs_f64(),
                ms(self.total) / f64::from(self.frames.max(1)),
                ms(self.worst),
                self.size.0,
                self.size.1
            );
        }
    }
}
