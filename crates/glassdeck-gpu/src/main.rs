//! glassdeck-gpu: the keyboard's own GPU renderer. It draws the built-in canvas, shown whenever
//! nothing else owns the screen, a canvas background, or an image background, into buffers it hands
//! the receiver's compositor.

#[cfg(target_os = "linux")]
mod compositor;

use clap::Parser;

#[derive(Parser)]
#[command(about = "The keyboard's GPU renderer: draws the built-in canvas, a canvas or image background, or key effects for the receiver")]
struct Cli {
    /// The receiver's compositor socket, which it passes when it starts us
    #[arg(long)]
    compositor_fd: Option<i32>,
    /// Draw this canvas background (.board) instead of the built-in gradient
    #[arg(long, conflicts_with = "image")]
    canvas: Option<std::path::PathBuf>,
    /// Show this image background (.board): drawn once, then left on screen
    #[arg(long)]
    image: Option<std::path::PathBuf>,
    /// Draw the built-in key effect, from the key presses the receiver sends
    #[arg(long, conflicts_with_all = ["canvas", "image"])]
    built_in_effect: bool,
    /// Draw this key effect (.board), a script or a shader, from the key presses the receiver sends
    #[arg(long, conflicts_with_all = ["canvas", "image", "built_in_effect"])]
    effect: Option<std::path::PathBuf>,
    /// The keyboard's physical layout, which places a scripted key effect's script.keys
    #[arg(long, value_enum, default_value_t = KeyLayout::Ansi, requires = "effect")]
    layout: KeyLayout,
    /// Draw this many frames with no receiver, then print what they cost
    #[arg(long)]
    bench: Option<u32>,
    /// Draw one frame at 10 s and write it here as raw RGBA, to compare canvases
    #[arg(long)]
    snapshot: Option<std::path::PathBuf>,
    /// Which driver draws a canvas or image on the keyboard's GPU
    #[arg(long, value_enum, default_value_t = Driver::Murrine)]
    driver: Driver,
    /// How the panel is mounted; on Flux's keyboard it's turned, and the video plane can't turn
    #[arg(long, value_enum, default_value_t = PanelRotation::Upright)]
    panel_rotation: PanelRotation,
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum KeyLayout {
    Ansi,
    Iso,
}

impl From<KeyLayout> for glassdeck_layout::Variant {
    fn from(layout: KeyLayout) -> Self {
        match layout {
            KeyLayout::Ansi => Self::Ansi,
            KeyLayout::Iso => Self::Iso,
        }
    }
}

/// Which driver draws a canvas or image on the keyboard's GPU.
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Driver {
    /// ARM's
    Gl,
    Murrine,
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
    use glassdeck_package::{CanvasFiles, Board};
    use glassdeck_gpu::offscreen::Offscreen;
    use glassdeck_gpu::program::CanvasProgram;

    let cli = Cli::parse();
    let path = cli.snapshot.context("on the PC, glassdeck-gpu only takes --snapshot")?;
    if let Some(image) = &cli.image {
        use glassdeck_gpu::image::{ImageProgram, Picture};
        let picture = Picture::read(&Board::open(image)?)?;
        let size = (picture.width, picture.height);
        let offscreen = Offscreen::new(size)?;
        ImageProgram::new(&offscreen.gl, &picture)?.draw(&offscreen.gl, offscreen.framebuffer(), size);
        let rgba: Vec<u8> = offscreen.read_rgb().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
        return std::fs::write(&path, rgba).with_context(|| format!("writing {}", path.display()));
    }
    let files = match &cli.canvas {
        Some(canvas) => CanvasFiles::read(&Board::open(canvas)?)?,
        None => glassdeck_gpu::built_in()?,
    };
    let size = glassdeck_draw::render_size(files.canvas.scale);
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
    if let Err(e) = glassdeck_luau::take_locale_from_environment() {
        eprintln!("error: {e:#}; scripts use the default locale");
    }
    linux::run(Cli::parse())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::AsFd;
    use std::thread;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail, ensure};
    use glassdeck_package::{Board, Content, EffectArea, EffectProgram, EffectShaderFiles, Kind};
    use glassdeck_proto::compositor::FromCompositor;

    use super::{Cli, Driver, PanelRotation};
    use crate::compositor::{Compositor, Received};
    use glassdeck_gpu::gpu::{BufferFormat, DisplayBuffer, Gpu};
    use glassdeck_gpu::image::Picture;
    use glassdeck_gpu::live::{self, Buffers, GpuDriver, LiveCanvas};
    use glassdeck_gpu::key_effects::{
        EFFECT_SCALE, KEEP_ON, KeyEffect, Layer, LayerAction, LayerEvent, Lifetime, Presses, draw_presses, drawing_area, layer_step, press_values, shader_lifetime,
    };
    use glassdeck_gpu::murrine_effect::MurrineEffect;
    use glassdeck_draw::Clock;
    use glassdeck_gpu::state::{CanvasState, ScriptCrashed};
    use glassdeck_gpu::widgets::murrine_display::MurrineDisplay;
    use glassdeck_proto::compositor::BufferLayout;
    use glassdeck_widget::Drawn;
    use std::os::fd::BorrowedFd;
    use glassdeck_gpu::widgets::rect::Rect;
    use glassdeck_gpu::widgets::screen::Screen;
    use glassdeck_package::PANEL;

    /// One on screen, one waiting for the flip, one being drawn.
    const BUFFERS: usize = 3;
    /// The most key effect frames a second
    const EFFECT_FRAME: Duration = Duration::from_micros(16_667);
    /// Key effects are drawn at this times the panel's size, and the display scales them up.
    /// One on screen, one waiting for the flip, and one to draw a new press into at once
    const EFFECT_BUFFERS: usize = 3;
    /// Longer than any key effect frame takes to draw
    const EFFECT_FENCE_WAIT: Duration = Duration::from_secs(1);
    const EFFECT_STATS_EVERY: Duration = Duration::from_secs(10);

    /// Some durations' count, average and worst.
    #[derive(Default)]
    struct Durations {
        count: u32,
        total: Duration,
        worst: Duration,
    }

    impl Durations {
        fn record(&mut self, took: Duration) {
            self.count += 1;
            self.total += took;
            self.worst = self.worst.max(took);
        }

        fn describe(&self) -> String {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            format!("{:.1} ms on average, {:.1} ms at worst", ms(self.total) / f64::from(self.count.max(1)), ms(self.worst))
        }
    }
    const DISPLAY_NEEDS_MURRINE: &str = "the display only takes compressed pictures, which only Murrine draws";
    const STATS_EVERY: Duration = Duration::from_secs(5);

    pub fn run(cli: Cli) -> Result<()> {
        let gpu = Gpu::open()?;
        let driver = match cli.driver {
            Driver::Gl => GpuDriver::Arms,
            Driver::Murrine => GpuDriver::Murrine,
        };
        let effect = match (&cli.effect, cli.built_in_effect) {
            (Some(board), _) => Some(open_effect(board, cli.layout.into())?),
            (None, true) => Some(LayerEffect::Shapes(KeyEffect::BuiltIn)),
            (None, false) => None,
        };
        if let Some(effect) = effect {
            let fd = cli.compositor_fd.context("key effects need --compositor-fd (from the receiver)")?;
            // SAFETY: the receiver hands us this socket at this number and nothing else owns it.
            let compositor = unsafe { Compositor::from_fd(fd) };
            return key_effects(&gpu, &compositor, cli.panel_rotation == PanelRotation::Turned180, effect).inspect_err(|e| {
                if let Some(ScriptCrashed(error)) = e.downcast_ref() {
                    compositor.script_crashed(error);
                }
            });
        }
        if let Some(path) = &cli.image {
            let fd = cli.compositor_fd.context("an image background needs --compositor-fd (from the receiver)")?;
            // SAFETY: the receiver hands us this socket at this number and nothing else owns it.
            let compositor = unsafe { Compositor::from_fd(fd) };
            return show_image(&gpu, &compositor, path, cli.panel_rotation, driver);
        }
        // SAFETY: the receiver hands us this socket at this number and nothing else owns it.
        let compositor = cli.compositor_fd.map(|fd| unsafe { Compositor::from_fd(fd) });
        draw_canvas(&cli, &gpu, driver, compositor.as_ref()).inspect_err(|e| {
            if let (Some(compositor), Some(ScriptCrashed(error))) = (&compositor, e.downcast_ref()) {
                compositor.script_crashed(error);
            }
        })
    }

    fn draw_canvas(cli: &Cli, gpu: &Gpu, driver: GpuDriver, compositor: Option<&Compositor>) -> Result<()> {
        let package = match &cli.canvas {
            Some(path) => Board::open(path).with_context(|| format!("opening the canvas {}", path.display()))?,
            None => glassdeck_gpu::built_in_package()?,
        };
        let Kind::Background(Content::Canvas(details)) = &package.manifest().kind else { bail!("{} isn't a canvas", package.id()) };
        let fps = details.frame_rate;
        let size = glassdeck_draw::render_size(details.scale);
        let buffers = match compositor {
            Some(_) => {
                ensure!(driver == GpuDriver::Murrine, DISPLAY_NEEDS_MURRINE);
                Buffers::Compressed((0..BUFFERS).map(|_| gpu.compressed(size.0, size.1)).collect::<Result<_>>()?)
            }
            None => Buffers::Linear((0..BUFFERS).map(|_| gpu.target(size.0, size.1, BufferFormat::Xrgb8888)).collect::<Result<_>>()?),
        };
        let modifier = buffers.shared()[0].1.modifier;
        // Only a canvas on the display is turned.
        let turned = compositor.is_some() && cli.panel_rotation == PanelRotation::Turned180;
        let mut canvas = LiveCanvas::new(gpu, &package, buffers, size, turned, driver)?;
        println!("glassdeck-gpu: {} at {}x{}, modifier {modifier:#x}, drawn with {}", gpu.renderer_name(), size.0, size.1, canvas.driver());
        if let Some(path) = &cli.snapshot {
            return snapshot(gpu, &mut canvas, path);
        }
        match (compositor, cli.bench) {
            (Some(compositor), None) => present(gpu, &mut canvas, compositor, fps),
            (None, Some(frames)) => bench(gpu, &mut canvas, frames),
            _ => bail!("give either --compositor-fd (from the receiver) or --bench"),
        }
    }

    fn present(gpu: &Gpu, canvas: &mut LiveCanvas, compositor: &Compositor, fps: u32) -> Result<()> {
        let ids = canvas.buffers().shared().into_iter().map(|(fd, layout)| compositor.register(fd, layout)).collect::<Result<Vec<_>>>()?;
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
            let drawn = canvas.draw(gpu, index, started.elapsed().as_secs_f32())?;
            for sent in canvas.state.take_messages() {
                compositor.send_script_message(sent.message, sent.payload)?;
            }
            match drawn {
                Some(took) => {
                    stats.add(took, canvas);
                    compositor.present(ids[index])?;
                }
                None => free.push(index),
            }
        }
    }

    /// Draws the picture once into one buffer and presents it; the compositor keeps showing it, so all
    /// that's left is to answer until the receiver closes the socket.
    fn show_image(gpu: &Gpu, compositor: &Compositor, path: &std::path::Path, rotation: PanelRotation, driver: GpuDriver) -> Result<()> {
        ensure!(driver == GpuDriver::Murrine, DISPLAY_NEEDS_MURRINE);
        let picture = Picture::read(&Board::open(path)?).with_context(|| format!("opening the image {}", path.display()))?;
        let buffer = live::image_for_display(gpu, &picture, rotation == PanelRotation::Turned180)?;
        let id = compositor.register(buffer.dma_buf.as_fd(), buffer.layout)?;
        compositor.present(id)?;
        println!("glassdeck-gpu: image {}x{} shown, drawn with {}", picture.width, picture.height, driver.name());
        loop {
            match compositor.receive(true)? {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(_) | FromCompositor::Data(_) | FromCompositor::ScriptMessage { .. }) | Received::Nothing => {}
                Received::Message(other) => bail!("the receiver sent {other:?} outside registration"),
            }
        }
    }

    /// What draws the key effect layer: shapes for the ring and scripts, or a shader.
    enum LayerEffect {
        Shapes(KeyEffect),
        Shader(EffectShaderFiles),
    }

    fn open_effect(board: &std::path::Path, layout: glassdeck_layout::Variant) -> Result<LayerEffect> {
        let package = Board::open(board)?;
        if package.manifest().effect().map(|details| details.program) == Some(EffectProgram::Shader) {
            return Ok(LayerEffect::Shader(EffectShaderFiles::read(&package)?));
        }
        drop(package);
        Ok(LayerEffect::Shapes(KeyEffect::scripted(board, layout, EFFECT_SCALE, None)?))
    }

    /// What draws the layer, and the GPU work it does that with. Each Murrine one is taken while it
    /// redraws and put back once that's worked.
    enum Painter {
        Shapes { effect: KeyEffect, murrine: Option<&'static mut MurrineDisplay> },
        Shader { area: EffectArea, linger: f32, state: CanvasState, started: Instant, clock: Clock, murrine: Option<&'static mut MurrineEffect> },
    }

    impl Painter {
        fn open<const N: usize>(effect: LayerEffect, buffers: [(BorrowedFd, BufferLayout); N], size: (u32, u32)) -> Result<Self> {
            Ok(match effect {
                LayerEffect::Shapes(effect) => Self::Shapes { effect, murrine: Some(MurrineDisplay::open(buffers, Rect::of_size(size))?) },
                LayerEffect::Shader(files) => Self::Shader {
                    area: files.details.area,
                    linger: files.details.linger,
                    state: CanvasState::for_effect(&files, None)?,
                    started: Instant::now(),
                    clock: Clock { seconds: 0.0, delta: 0.0, index: 0 },
                    murrine: Some(MurrineEffect::open(&files, buffers, Rect::of_size(size))?),
                },
            })
        }

        fn lifetime(&self) -> Lifetime {
            match self {
                Self::Shapes { effect, .. } => effect.lifetime(),
                Self::Shader { linger, .. } => shader_lifetime(*linger),
            }
        }

        /// Options from the effect's host half, for its script.
        fn deliver_options(&self, payload: &[u8]) -> Result<()> {
            match self {
                Self::Shapes { effect, .. } => effect.deliver_options(payload),
                Self::Shader { state, .. } => state.deliver_options(payload),
            }
        }

        /// A message from the effect's host half, for its script.
        fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
            match self {
                Self::Shapes { effect, .. } => effect.deliver_message(message, payload),
                Self::Shader { state, .. } => state.deliver_message(message, payload),
            }
        }

        /// Sends what the effect's script sent its host half since the last call.
        fn send_messages(&self, compositor: &Compositor) -> Result<()> {
            let sent = match self {
                Self::Shapes { effect, .. } => effect.take_messages(),
                Self::Shader { state, .. } => state.take_messages(),
            };
            for sent in sent {
                compositor.send_script_message(sent.message, sent.payload)?;
            }
            Ok(())
        }

        fn kind(&self) -> &'static str {
            match self {
                Self::Shapes { effect: KeyEffect::BuiltIn, .. } => "the built-in key effect",
                Self::Shapes { effect: KeyEffect::Scripted { .. }, .. } => "a scripted key effect",
                Self::Shader { .. } => "a shader key effect",
            }
        }

        /// Puts each live press on its layer of `screen`, so what changed is redrawn, and lets go of
        /// presses whose effect has finished.
        fn place(&mut self, presses: &mut Presses, screen: &mut Screen, now: Instant, size: (u32, u32)) -> Result<()> {
            match self {
                Self::Shapes { effect, .. } => draw_presses(effect, presses, screen, now, size),
                Self::Shader { area, .. } => {
                    for (layer, press) in presses.iter() {
                        match drawing_area(*area, press, size, EFFECT_SCALE) {
                            Some((at, _)) => screen.put(layer, at, Drawn::Scene(Vec::new()))?,
                            None => screen.remove(layer),
                        }
                    }
                    Ok(())
                }
            }
        }

        /// Redraws `stale` parts of buffer `index`, and waits for the GPU.
        #[allow(clippy::too_many_arguments)]
        fn redraw(&mut self, screen: &mut Screen, presses: &Presses, index: usize, stale: &[Rect], now: Instant, size: (u32, u32), turned: bool) -> Result<()> {
            const PUT_BACK: &str = "the painter is put back after every redraw that works";
            match self {
                Self::Shapes { murrine, .. } => {
                    let unused = screen.take_unused();
                    let (drawn, fence) = murrine.take().expect(PUT_BACK).redraw(index, &screen.scenes(), stale, &unused, turned)?;
                    fence.wait(EFFECT_FENCE_WAIT).context("waiting for a key effect frame")?;
                    *murrine = Some(drawn.finish()?);
                }
                Self::Shader { area, state, started, clock, murrine, .. } => {
                    if let Some(step) = state.step(now.saturating_duration_since(*started).as_secs_f32())? {
                        *clock = step.clock;
                    }
                    let drawn: Vec<_> = presses.iter().filter_map(|(_, press)| drawing_area(*area, press, size, EFFECT_SCALE).map(|(at, _)| (at, press_values(press, now)))).collect();
                    let (done, fence) = murrine.take().expect(PUT_BACK).redraw(index, &drawn, stale, *clock, state.inputs(), turned)?;
                    fence.wait(EFFECT_FENCE_WAIT).context("waiting for a key effect frame")?;
                    *murrine = Some(done.finish()?);
                }
            }
            Ok(())
        }
    }

    /// Draws `effect` for every press the receiver sends, on the key effect layer, and clears the layer
    /// once every effect has finished. `turned`: the panel is mounted upside down.
    fn key_effects(gpu: &Gpu, compositor: &Compositor, turned: bool, effect: LayerEffect) -> Result<()> {
        let scaled = |side: u16| (f32::from(side) * EFFECT_SCALE).round() as u32;
        let size = (scaled(PANEL.0), scaled(PANEL.1));
        let buffers = (0..EFFECT_BUFFERS).map(|_| gpu.plain(size.0, size.1, BufferFormat::Argb8888)).collect::<Result<Vec<_>>>()?;
        let buffers: [DisplayBuffer; EFFECT_BUFFERS] = buffers.try_into().map_err(|_| anyhow::anyhow!("there aren't {EFFECT_BUFFERS} key effect buffers"))?;
        let ids = buffers.iter().map(|buffer| compositor.register(buffer.dma_buf.as_fd(), buffer.layout)).collect::<Result<Vec<_>>>()?;
        let mut painter = Painter::open(effect, buffers.each_ref().map(|buffer| (buffer.dma_buf.as_fd(), buffer.layout)), size)?;
        let mut screen = Screen::with_buffers(size, EFFECT_BUFFERS);
        let mut presses = Presses::new(painter.lifetime());
        let mut free: Vec<usize> = (0..buffers.len()).collect();
        let mut layer = Layer::Off;
        let mut due = Instant::now();
        // The first key down not yet in a frame handed over
        let mut key_at: Option<Instant> = None;
        let (mut drawing, mut handing, mut stats_since) = (Durations::default(), Durations::default(), Instant::now());
        println!("glassdeck-gpu: {}, at {}x{}", painter.kind(), size.0, size.1);
        loop {
            let busy = !presses.is_empty() || layer == Layer::Effects;
            let received = match (free.is_empty(), busy, layer) {
                (true, ..) | (false, false, Layer::Off) => compositor.receive(true)?,
                (false, false, Layer::Wiped { since }) => compositor.receive_within((since + KEEP_ON).saturating_duration_since(Instant::now()))?,
                _ => compositor.receive(false)?,
            };
            match received {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(id)) => {
                    free.push(ids.iter().position(|&known| known == id).context("released a buffer we never registered")?);
                    continue;
                }
                Received::Message(FromCompositor::Key { key, down: true, at }) => {
                    let now = Instant::now();
                    key_at.get_or_insert(now);
                    presses.down(key, at, now);
                    continue;
                }
                Received::Message(FromCompositor::Key { key, down: false, .. }) => {
                    presses.up(key, Instant::now());
                    continue;
                }
                Received::Message(FromCompositor::Data(payload)) => {
                    painter.deliver_options(&payload)?;
                    painter.send_messages(compositor)?;
                    continue;
                }
                Received::Message(FromCompositor::ScriptMessage { message, payload, .. }) => {
                    painter.deliver_message(message, &payload)?;
                    painter.send_messages(compositor)?;
                    continue;
                }
                Received::Message(other) => bail!("the receiver sent {other:?} to a key effect"),
                Received::Nothing => {}
            }
            let now = Instant::now();
            for finished in presses.tick(now) {
                screen.remove(finished);
            }
            if presses.is_empty() && layer != Layer::Effects {
                let action;
                (layer, action) = layer_step(layer, LayerEvent::Idle(now));
                if action == LayerAction::TakeOff {
                    compositor.clear()?;
                }
                continue;
            }
            let Some(index) = free.pop() else { continue };
            // A new press is drawn at once; only frames that just move effects on wait for their turn.
            if due > now && key_at.is_none() {
                thread::sleep(due - now);
            }
            due = (due + EFFECT_FRAME).max(Instant::now());
            let now = Instant::now();
            if stats_since.elapsed() >= EFFECT_STATS_EVERY {
                if handing.count > 0 {
                    println!(
                        "key effect frames: {} drawn in {}; key down to handed over {}",
                        drawing.count,
                        drawing.describe(),
                        handing.describe()
                    );
                }
                (drawing, handing, stats_since) = (Durations::default(), Durations::default(), now);
            }
            painter.place(&mut presses, &mut screen, now, size)?;
            let stale = screen.take_stale(index)?;
            if stale.is_empty() {
                free.push(index);
                continue;
            }
            painter.redraw(&mut screen, &presses, index, &stale, now, size, turned)?;
            painter.send_messages(compositor)?;
            drawing.record(now.elapsed());
            compositor.present(ids[index])?;
            if let Some(key_at) = key_at.take() {
                handing.record(key_at.elapsed());
            }
            (layer, _) = layer_step(layer, LayerEvent::Drew { effects: !presses.is_empty(), at: now });
        }
    }

    fn bench(gpu: &Gpu, canvas: &mut LiveCanvas, frames: u32) -> Result<()> {
        let mut stats = Stats::new();
        let started = Instant::now();
        for frame in 0..frames {
            let index = frame as usize % canvas.buffers().len();
            if let Some(took) = canvas.draw(gpu, index, started.elapsed().as_secs_f32())? {
                stats.add(took, canvas);
            }
        }
        stats.print();
        Ok(())
    }

    fn snapshot(gpu: &Gpu, canvas: &mut LiveCanvas, path: &std::path::Path) -> Result<()> {
        use glow::HasContext;
        canvas.draw(gpu, 0, 10.0)?;
        let target = &canvas.targets()?[0];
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
        fn add(&mut self, took: Duration, canvas: &LiveCanvas) {
            self.frames += 1;
            self.total += took;
            self.worst = self.worst.max(took);
            self.size = canvas.size();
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
