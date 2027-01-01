//! glassdeck-gpu: the keyboard's own GPU renderer. It draws the built-in canvas, shown whenever
//! nothing else owns the screen, a canvas background, or an image background, into buffers it hands
//! the receiver's compositor.

#[cfg(target_os = "linux")]
mod compositor;

use glassdeck_gpu::job::Job;

/// For a canvas drawn offscreen, which no receiver logs.
fn print_here() -> glassdeck_luau::Print {
    std::rc::Rc::new(|text| println!("keyboard.luau: {text}"))
}

/// On the PC only a snapshot works, through the same shader and script the keyboard runs.
#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::{Context, bail};
    use glassdeck_gpu::image::{ImageProgram, Picture};
    use glassdeck_gpu::offscreen::Offscreen;
    use glassdeck_gpu::program::CanvasProgram;
    use glassdeck_package::{Board, CanvasFiles, Content, Kind};

    let Job::Snapshot { out, board, layout, .. } = Job::from_command_line() else {
        bail!("on the PC, glassdeck-gpu only takes snapshot");
    };
    let package = match &board {
        Some(path) => Board::open(path)?,
        None => glassdeck_gpu::built_in_package()?,
    };
    let offscreen = match &package.manifest().kind {
        Kind::Background(Content::Image { .. }) => {
            let picture = Picture::read(&package)?;
            let size = (picture.width, picture.height);
            let offscreen = Offscreen::new(size)?;
            ImageProgram::new(&offscreen.gl, &picture)?.draw(&offscreen.gl, offscreen.framebuffer(), size);
            offscreen
        }
        Kind::Background(Content::Canvas(_)) => {
            let files = CanvasFiles::read(&package)?;
            let size = glassdeck_draw::render_size(files.canvas.scale);
            let offscreen = Offscreen::new(size)?;
            println!("glassdeck-gpu: {} at {}x{}", offscreen.renderer_name(), size.0, size.1);
            let mut canvas = CanvasProgram::new(&offscreen.gl, files, print_here(), layout.into())?;
            canvas.draw(&offscreen.gl, offscreen.framebuffer(), size, 10.0)?;
            offscreen
        }
        _ => bail!("{} is neither a canvas nor an image", package.id()),
    };
    // Fragment row 0 first, as the keyboard's snapshots come out of glReadPixels, so the two compare directly.
    let rgba: Vec<u8> = offscreen.read_rgb().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
    std::fs::write(&out, rgba).with_context(|| format!("writing {}", out.display()))
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    if let Err(e) = glassdeck_luau::take_locale_from_environment() {
        eprintln!("error: {e:#}; scripts use the default locale");
    }
    linux::run(Job::from_command_line())
}

#[cfg(target_os = "linux")]
mod linux {
    use super::print_here;
    use std::os::fd::AsFd;
    use std::path::Path;
    use std::rc::Rc;
    use std::thread;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};
    use glassdeck_luau::Print;
    use glassdeck_package::{Board, CanvasFiles, Content, Kind};
    use glassdeck_proto::compositor::{FromCompositor, KeyChange};

    use crate::compositor::{Compositor, Received};
    use glassdeck_gpu::gpu::{BufferFormat, DisplayBuffer, Gpu};
    use glassdeck_gpu::image::Picture;
    use glassdeck_gpu::job::{Display, Driver, Job, KeyboardLayout, PanelRotation};
    use glassdeck_gpu::live::{self, Buffers, GpuDriver, LiveCanvas};
    use glassdeck_gpu::key_effects::{EFFECT_SCALE, KEEP_ON, Layer, LayerAction, LayerEvent, Presses, layer_step};
    use glassdeck_gpu::effect_layer::{LayerEffect, Painter, StaleBuffer};
    use glassdeck_gpu::host_frame;
    use glassdeck_gpu::pacing::{Pacing, Vblanks};
    use glassdeck_gpu::state::{CanvasState, ScriptCrashed, ScriptSetup};
    use glassdeck_gpu::widgets::screen::Screen;
    use glassdeck_package::PANEL;

    /// One on screen, one waiting for the flip, one being drawn.
    const BUFFERS: usize = 3;
    /// The most key effect frames a second
    const EFFECT_FRAME: Duration = Duration::from_micros(16_667);
    /// One on screen, one waiting for the flip, and one to draw a new press into at once
    const EFFECT_BUFFERS: usize = 3;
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

    /// How long key effect frames took since `since`.
    struct EffectStats {
        since: Instant,
        drawing: Durations,
        /// From a key going down to its frame being handed over
        handing: Durations,
    }

    impl EffectStats {
        fn since(since: Instant) -> Self {
            Self { since, drawing: Durations::default(), handing: Durations::default() }
        }

        /// Says nothing when no key was pressed.
        fn print(&self) {
            let Self { drawing, handing, .. } = self;
            if handing.count > 0 {
                println!("key effect frames: {} drawn in {}; key down to handed over {}", drawing.count, drawing.describe(), handing.describe());
            }
        }
    }

    const STATS_EVERY: Duration = Duration::from_secs(5);

    fn log_unfreed() {
        for unfreed in murrine::take_unfreed() {
            eprintln!("error: {unfreed}");
        }
    }

    pub fn run(job: Job) -> Result<()> {
        let result = run_job(job);
        log_unfreed();
        result
    }

    fn run_job(job: Job) -> Result<()> {
        match job {
            Job::Canvas { board, layout, display } => {
                let compositor = connect(display.compositor_fd);
                let show = || show_canvas(&Gpu::open()?, &compositor, board.as_deref(), layout, display.panel_rotation);
                show().inspect_err(tell_why(&compositor))
            }
            Job::ScriptForHost { board, layout, compositor_fd } => {
                let compositor = connect(compositor_fd);
                script_for_host(&board, layout, &compositor).inspect_err(tell_why(&compositor))
            }
            Job::Image { board, display } => {
                let compositor = connect(display.compositor_fd);
                let show = || show_image(&Gpu::open()?, &compositor, &board, display.panel_rotation);
                show().inspect_err(tell_why(&compositor))
            }
            Job::BuiltInEffect { display } => show_effects(display, |_| Ok(LayerEffect::built_in(EFFECT_SCALE))),
            Job::Effect { board, layout, font, display } => {
                show_effects(display, |print| LayerEffect::open(&board, ScriptSetup { layout: layout.into(), print }, EFFECT_SCALE, || font_from(&font)))
            }
            Job::Bench { frames, board, layout, driver } => {
                let gpu = Gpu::open()?;
                let (mut canvas, _) = open_canvas(&gpu, board.as_deref(), layout, Target::Offscreen(driver))?;
                bench(&gpu, &mut canvas, frames)
            }
            Job::Snapshot { out, board, layout, driver } => {
                let gpu = Gpu::open()?;
                let (mut canvas, _) = open_canvas(&gpu, board.as_deref(), layout, Target::Offscreen(driver))?;
                snapshot(&gpu, &mut canvas, &out)
            }
        }
    }

    fn connect(compositor_fd: i32) -> Rc<Compositor> {
        // SAFETY: the receiver hands us this socket at this number and nothing else owns it.
        Rc::new(unsafe { Compositor::from_fd(compositor_fd) })
    }

    fn tell_why(compositor: &Compositor) -> impl Fn(&anyhow::Error) + '_ {
        |e| match e.downcast_ref() {
            Some(ScriptCrashed(error)) => compositor.script_crashed(error),
            None => compositor.failed(&format!("{e:#}")),
        }
    }

    /// Sends what a script prints to the receiver, which logs it.
    fn print_to(compositor: &Rc<Compositor>) -> Print {
        let compositor = Rc::clone(compositor);
        Rc::new(move |text| compositor.script_printed(text))
    }

    /// Where a canvas's frames go. Only Murrine draws the compressed pictures the display takes.
    enum Target<'a> {
        Display(PanelRotation, &'a Rc<Compositor>),
        Offscreen(Driver),
    }

    /// The canvas, ready to draw, and its frame rate.
    fn open_canvas(gpu: &Gpu, board: Option<&Path>, layout: KeyboardLayout, target: Target) -> Result<(LiveCanvas, u32)> {
        let package = match board {
            Some(path) => Board::open(path).with_context(|| format!("opening the canvas {}", path.display()))?,
            None => glassdeck_gpu::built_in_package()?,
        };
        let Kind::Background(Content::Canvas(details)) = &package.manifest().kind else { bail!("{} isn't a canvas", package.id()) };
        let size = glassdeck_draw::render_size(details.scale);
        let (buffers, turned, driver, print) = match target {
            Target::Display(rotation, compositor) => {
                let buffers = (0..BUFFERS).map(|_| gpu.compressed(size.0, size.1)).collect::<Result<_>>()?;
                (Buffers::Compressed(buffers), rotation == PanelRotation::Turned180, GpuDriver::Murrine, print_to(compositor))
            }
            Target::Offscreen(driver) => {
                let buffers = (0..BUFFERS).map(|_| gpu.target(size.0, size.1, BufferFormat::Xrgb8888)).collect::<Result<_>>()?;
                let driver = match driver {
                    Driver::Gl => GpuDriver::Arms,
                    Driver::Murrine => GpuDriver::Murrine,
                };
                (Buffers::Linear(buffers), false, driver, print_here())
            }
        };
        let modifier = buffers.shared()[0].1.modifier;
        let canvas = LiveCanvas::new(gpu, &package, buffers, size, turned, driver, ScriptSetup { layout: layout.into(), print })?;
        println!("glassdeck-gpu: {} at {}x{}, modifier {modifier:#x}, drawn with {}", gpu.renderer_name(), size.0, size.1, canvas.driver());
        Ok((canvas, details.frame_rate))
    }

    fn show_canvas(gpu: &Gpu, compositor: &Rc<Compositor>, board: Option<&Path>, layout: KeyboardLayout, rotation: PanelRotation) -> Result<()> {
        let (mut canvas, fps) = open_canvas(gpu, board, layout, Target::Display(rotation, compositor))?;
        present(gpu, &mut canvas, compositor, fps)
    }

    /// The font file a script effect draws text with, kept while the process runs.
    fn font_from(file: &Path) -> Result<&'static fontdue::Font> {
        Ok(Box::leak(Box::new(glassdeck_widget::load_font(file)?)))
    }

    fn show_effects(display: Display, open: impl FnOnce(Print) -> Result<LayerEffect>) -> Result<()> {
        let compositor = connect(display.compositor_fd);
        let show = || key_effects(&Gpu::open()?, &compositor, display.panel_rotation == PanelRotation::Turned180, open(print_to(&compositor))?);
        show().inspect_err(tell_why(&compositor))
    }

    fn present(gpu: &Gpu, canvas: &mut LiveCanvas, compositor: &Compositor, fps: u32) -> Result<()> {
        let ids = canvas.buffers().shared().into_iter().map(|(fd, layout)| compositor.register(fd, layout)).collect::<Result<Vec<_>>>()?;
        let mut free: Vec<usize> = (0..ids.len()).collect();
        let period = Duration::from_secs_f64(1.0 / f64::from(fps));
        let started = Instant::now();
        let mut pacing = Pacing::new(period, started);
        let mut stats = Stats::new();
        // Whether the script heard something since the last frame; the first frame always draws.
        let mut stirred = true;
        loop {
            let next = if free.is_empty() { None } else { canvas.state.next_draw(pacing.next_start(), stirred) };
            let received = match next {
                Some(next) if next <= Instant::now() => compositor.receive(false)?,
                Some(next) => receive_until(compositor, Some(next))?,
                None => compositor.receive(true)?,
            };
            match received {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(id)) => {
                    let index = ids.iter().position(|&known| known == id).context("the receiver released a buffer that wasn't registered")?;
                    free.push(index);
                    continue;
                }
                Received::Message(FromCompositor::Data(payload)) => {
                    canvas.state.deliver_options(&payload)?;
                    stirred = true;
                    continue;
                }
                Received::Message(FromCompositor::ScriptMessage { message, payload }) => {
                    canvas.state.deliver_message(message, &payload)?;
                    stirred = true;
                    continue;
                }
                Received::Message(FromCompositor::Key(KeyChange { key, down, .. })) => {
                    canvas.state.deliver_key(key, down)?;
                    stirred = true;
                    continue;
                }
                Received::Message(FromCompositor::Shown { at_ns, every_ns }) => {
                    pacing.shown(vblanks(at_ns, every_ns)?);
                    continue;
                }
                Received::Message(message @ (FromCompositor::Registered(_) | FromCompositor::Refused { .. })) => {
                    bail!("the receiver sent {message:?} outside registration")
                }
                Received::Message(message @ FromCompositor::SendEverything) => bail!("the receiver sent {message:?} to a canvas the keyboard draws"),
                Received::Nothing => {}
            }
            if next.is_none_or(|next| next > Instant::now()) {
                continue;
            }
            pacing.frame_started(Instant::now());
            stirred = false;
            let index = free.pop().expect("a free buffer, as there was a next frame");
            let drawn = canvas.draw(gpu, index, started.elapsed().as_secs_f32())?;
            match drawn {
                Some(took) => {
                    stats.add(took, canvas);
                    compositor.present(ids[index])?;
                    log_unfreed();
                }
                None => free.push(index),
            }
        }
    }

    /// Runs the canvas's script at its frame rate and sends each frame for the host to draw. It draws
    /// nothing itself, so it never opens the GPU.
    fn script_for_host(path: &Path, layout: KeyboardLayout, compositor: &Rc<Compositor>) -> Result<()> {
        let files = CanvasFiles::read(&Board::open(path).with_context(|| format!("opening the canvas {}", path.display()))?)?;
        let mut state = CanvasState::new(&files, print_to(compositor), layout.into())?;
        let period = Duration::from_secs_f64(1.0 / f64::from(files.canvas.frame_rate));
        println!("glassdeck-gpu: running {}'s script; the host draws it", path.display());
        let started = Instant::now();
        let mut due = started;
        let mut everything = false;
        loop {
            match compositor.receive(false)? {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Data(payload)) => {
                    state.deliver_options(&payload)?;
                    continue;
                }
                Received::Message(FromCompositor::ScriptMessage { message, payload }) => {
                    state.deliver_message(message, &payload)?;
                    continue;
                }
                Received::Message(FromCompositor::Key(KeyChange { key, down, .. })) => {
                    state.deliver_key(key, down)?;
                    continue;
                }
                Received::Message(FromCompositor::SendEverything) => {
                    everything = true;
                    continue;
                }
                Received::Message(
                    message @ (FromCompositor::Registered(_) | FromCompositor::Refused { .. } | FromCompositor::Released(_) | FromCompositor::Shown { .. }),
                ) => bail!("the receiver sent {message:?} to a canvas the host draws"),
                Received::Nothing => {}
            }
            let now = Instant::now();
            if due > now {
                thread::sleep(due - now);
            }
            due = (due + period).max(Instant::now());
            let seconds = started.elapsed().as_secs_f32();
            let step = match std::mem::take(&mut everything) {
                true => Some(state.step_with_everything(seconds)?),
                false => state.step(seconds)?,
            };
            if let Some(step) = step {
                compositor.send_frame(host_frame::frame_of(&files.canvas.inputs, &step))?;
            }
        }
    }

    /// Draws the picture once into one buffer and presents it; the compositor keeps showing it, so all
    /// that's left is to answer until the receiver closes the socket.
    fn show_image(gpu: &Gpu, compositor: &Compositor, path: &Path, rotation: PanelRotation) -> Result<()> {
        let picture = Picture::read(&Board::open(path)?).with_context(|| format!("opening the image {}", path.display()))?;
        let buffer = live::image_for_display(gpu, &picture, rotation == PanelRotation::Turned180)?;
        let id = compositor.register(buffer.dma_buf.as_fd(), buffer.layout)?;
        compositor.present(id)?;
        println!("glassdeck-gpu: image {}x{} shown, drawn with {}", picture.width, picture.height, GpuDriver::Murrine.name());
        loop {
            match compositor.receive(true)? {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(_) | FromCompositor::Data(_) | FromCompositor::ScriptMessage { .. } | FromCompositor::Shown { .. })
                | Received::Nothing => {}
                Received::Message(
                    message @ (FromCompositor::Registered(_) | FromCompositor::Refused { .. } | FromCompositor::Key(_) | FromCompositor::SendEverything),
                ) => bail!("the receiver sent {message:?} outside registration"),
            }
        }
    }

    /// The vblanks a `Shown` gives, on this process's clock: the receiver's is CLOCK_MONOTONIC too.
    fn vblanks(at_ns: u64, every_ns: u64) -> Result<Vblanks> {
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let now_ns = now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64;
        let ago = Duration::from_nanos(now_ns.saturating_sub(at_ns));
        let at = Instant::now().checked_sub(ago).context("a vblank is earlier than the start of this process's clock")?;
        Vblanks::new(at, Duration::from_nanos(every_ns)).context("the receiver's vblanks are 0 ns apart")
    }

    /// Waits for a message until `until`, or for as long as it takes without one.
    fn receive_until(compositor: &Compositor, until: Option<Instant>) -> Result<Received> {
        match until {
            Some(until) => compositor.receive_within(until.saturating_duration_since(Instant::now())),
            None => compositor.receive(true),
        }
    }

    fn effect_buffers(gpu: &Gpu, size: (u32, u32)) -> Result<[DisplayBuffer; EFFECT_BUFFERS]> {
        let buffers = (0..EFFECT_BUFFERS).map(|_| gpu.plain(size.0, size.1, BufferFormat::Argb8888)).collect::<Result<Vec<_>>>()?;
        buffers.try_into().map_err(|_| anyhow::anyhow!("there aren't {EFFECT_BUFFERS} key effect buffers"))
    }

    /// Draws `effect` for every press the receiver sends, on the key effect layer, and clears the layer
    /// once every effect has finished. `turned`: the panel is mounted upside down.
    fn key_effects(gpu: &Gpu, compositor: &Compositor, turned: bool, effect: LayerEffect) -> Result<()> {
        let scaled = |side: u16| (f32::from(side) * EFFECT_SCALE).round() as u32;
        let size = (scaled(PANEL.0), scaled(PANEL.1));
        let buffers = effect_buffers(gpu, size)?;
        let ids = buffers.iter().map(|buffer| compositor.register(buffer.dma_buf.as_fd(), buffer.layout)).collect::<Result<Vec<_>>>()?;
        let mut painter = Painter::open(effect, buffers.each_ref().map(|buffer| (buffer.dma_buf.as_fd(), buffer.layout)), size)?;
        let mut screen = Screen::with_buffers(size, EFFECT_BUFFERS);
        let mut presses = Presses::new(painter.lifetime());
        let mut free: Vec<usize> = (0..buffers.len()).collect();
        let mut layer = Layer::Off;
        let mut pacing = Pacing::new(EFFECT_FRAME, Instant::now());
        // The first key down not yet in a frame handed over
        let mut key_at: Option<Instant> = None;
        let mut stats = EffectStats::since(Instant::now());
        println!("glassdeck-gpu: {}, at {}x{}", painter.kind(), size.0, size.1);
        loop {
            let busy = !presses.is_empty() || layer == Layer::Effects;
            let timer = painter.next_timer();
            let received = match (free.is_empty(), busy, layer) {
                (true, ..) | (false, false, Layer::Off) => receive_until(compositor, timer)?,
                (false, false, Layer::Wiped { since }) => receive_until(compositor, Some(timer.map_or(since + KEEP_ON, |timer| timer.min(since + KEEP_ON))))?,
                _ => compositor.receive(false)?,
            };
            painter.run_due_timers(Instant::now())?;
            match received {
                Received::Closed => return Ok(()),
                Received::Message(FromCompositor::Released(id)) => {
                    free.push(ids.iter().position(|&known| known == id).context("the receiver released a buffer that wasn't registered")?);
                    continue;
                }
                Received::Message(FromCompositor::Shown { at_ns, every_ns }) => {
                    pacing.shown(vblanks(at_ns, every_ns)?);
                    continue;
                }
                Received::Message(FromCompositor::Key(KeyChange { key, down: true, at })) => {
                    let now = Instant::now();
                    key_at.get_or_insert(now);
                    painter.deliver_key(key, true)?;
                    presses.down(key, at, now);
                    continue;
                }
                Received::Message(FromCompositor::Key(KeyChange { key, down: false, .. })) => {
                    painter.deliver_key(key, false)?;
                    presses.up(key, Instant::now());
                    continue;
                }
                Received::Message(FromCompositor::Data(payload)) => {
                    painter.deliver_options(&payload)?;
                    continue;
                }
                Received::Message(FromCompositor::ScriptMessage { message, payload }) => {
                    painter.deliver_message(message, &payload)?;
                    continue;
                }
                Received::Message(message @ (FromCompositor::Registered(_) | FromCompositor::Refused { .. } | FromCompositor::SendEverything)) => {
                    bail!("the receiver sent {message:?} to a key effect")
                }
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
            let start = pacing.next_start();
            if start > now && key_at.is_none() {
                thread::sleep(start - now);
            }
            let now = Instant::now();
            pacing.frame_started(now);
            if stats.since.elapsed() >= EFFECT_STATS_EVERY {
                stats.print();
                stats = EffectStats::since(now);
            }
            painter.place(&mut presses, &mut screen, now, size)?;
            let stale = screen.take_stale(index)?;
            if stale.is_empty() {
                free.push(index);
                continue;
            }
            painter.redraw(&mut screen, &presses, now, &StaleBuffer { index, stale: &stale, size, turned })?;
            stats.drawing.record(now.elapsed());
            compositor.present(ids[index])?;
            log_unfreed();
            if let Some(key_at) = key_at.take() {
                stats.handing.record(key_at.elapsed());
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

    fn snapshot(gpu: &Gpu, canvas: &mut LiveCanvas, path: &Path) -> Result<()> {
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
