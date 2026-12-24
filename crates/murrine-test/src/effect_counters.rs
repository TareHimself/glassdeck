//! Counts what the GPU does for the same shader effect presses with Murrine and ARM's driver. Each frame
//! is one cleared pass over the whole layer, with every press drawn over all of it, as an effect whose
//! area is the whole board draws them. The counters cover the whole GPU, so "idle" measures the live
//! display's work over a typical frame. Each case's last frame is also compared, pixel by pixel.

use std::os::fd::AsFd;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_draw::gl::{GlEffect, GlLayer, PressValues};
use glassdeck_draw::{Clock, Values};
use glassdeck_gpu::gpu::{BufferFormat, DisplayBuffer, Gpu, Target};
use glassdeck_gpu::murrine_effect::MurrineEffect;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_layout::{Layout, Variant};
use glassdeck_package::{Board, EffectShaderFiles, PANEL};
use glow::HasContext;
use murrine::counters::{G52, Sample};

use crate::arm::read_rgb;
use crate::bench::{boards, middle};
use crate::compare::Differences;
use crate::counted::columns;
use crate::effects::Watch;

const SCALES: [f32; 2] = [0.5, 1.0];
const PRESSES: [usize; 2] = [1, 8];
const BUFFERS: usize = 3;
/// Not counted: the first frames fill caches.
const WARM_UP: u32 = 3;
const COUNTED: u32 = 15;
const FRAME: f32 = 1.0 / 60.0;
/// Each press's age on the first frame: late enough that ripple's second ring has started
const FIRST_AGE: f32 = 0.25;

pub fn run(folder: &Path) -> Result<()> {
    let gpu = Gpu::open()?;
    let mut watch = Watch::start()?;
    println!("effect, presses, size, counter: ours; ARM's; idle (medians of {COUNTED} frames)");
    for scale in SCALES {
        let layer = Layer::new(&gpu, scale)?;
        for board in boards(folder)? {
            let name = board.file_stem().context("an effect has no name")?.to_string_lossy().into_owned();
            let files = EffectShaderFiles::read(&Board::open(&board)?).with_context(|| format!("{name} isn't a shader effect"))?;
            ensure!(files.script.is_none(), "{name} has a script, which this doesn't run");
            let murrine = MurrineEffect::open(&files, layer.plain.each_ref().map(|buffer| (buffer.dma_buf.as_fd(), buffer.layout)), Rect::of_size(layer.size))?;
            let mut drawers = Drawers { ours: Some(murrine), arms: GlEffect::new(&gpu.gl, &files.fragment)? };
            for presses in PRESSES {
                let case = format!("{name}, {presses} on the whole layer, {}x{}", layer.size.0, layer.size.1);
                count(&gpu, &mut watch, &layer, &mut drawers, presses, &case).with_context(|| format!("counting {case}"))?;
            }
            drawers.arms.delete(&gpu.gl);
        }
    }
    Ok(())
}

/// Buffers for each driver to draw a layer `size` into.
struct Layer {
    size: (u32, u32),
    plain: [DisplayBuffer; BUFFERS],
    /// The plain buffers, for GL to read
    views: Vec<Target>,
    targets: Vec<Target>,
}

impl Layer {
    fn new(gpu: &Gpu, scale: f32) -> Result<Self> {
        let size = ((f32::from(PANEL.0) * scale).round() as u32, (f32::from(PANEL.1) * scale).round() as u32);
        let plain = (0..BUFFERS).map(|_| gpu.plain(size.0, size.1, BufferFormat::Argb8888)).collect::<Result<Vec<_>>>()?;
        let views = plain.iter().map(|buffer| gpu.import(buffer.dma_buf.try_clone()?, buffer.layout)).collect::<Result<Vec<_>>>()?;
        let plain = plain.try_into().map_err(|_| anyhow!("there aren't {BUFFERS} buffers"))?;
        let targets = (0..BUFFERS).map(|_| gpu.target(size.0, size.1, BufferFormat::Argb8888)).collect::<Result<Vec<_>>>()?;
        Ok(Self { size, plain, views, targets })
    }

    fn compare(&self, gpu: &Gpu, index: usize) -> Result<Differences> {
        let read = |targets: &[Target]| read_rgb(&gpu.gl, targets.get(index).with_context(|| format!("there's no buffer {index}"))?.framebuffer, self.size);
        Differences::between(&read(&self.views)?, &read(&self.targets)?)
    }
}

struct Drawers {
    /// `None` only after Murrine failed
    ours: Option<&'static mut MurrineEffect>,
    arms: GlEffect,
}

#[derive(Clone, Copy)]
enum Driver {
    Ours,
    Arms,
}

/// What one driver's counted frames saw.
#[derive(Default)]
struct Run {
    times: Vec<Duration>,
    samples: Vec<Sample>,
    clocks: Vec<u32>,
}

fn count(gpu: &Gpu, watch: &mut Watch, layer: &Layer, drawers: &mut Drawers, presses: usize, case: &str) -> Result<()> {
    let keys = Layout::new(Variant::Ansi).keys;
    let chosen: Vec<usize> = if presses == 1 { vec![keys.len() / 2] } else { (0..presses).map(|n| keys.len() * (2 * n + 1) / (2 * presses)).collect() };
    let (mut ours, mut arms) = (Run::default(), Run::default());
    for n in 0..WARM_UP + COUNTED {
        let clock = Clock { seconds: n as f32 * FRAME, delta: FRAME, index: n };
        let pressed: Vec<PressValues> = chosen
            .iter()
            .map(|&key| {
                let at = keys[key];
                PressValues { key_index: key as u32, key_center: [at.x + at.width / 2.0, at.y + at.height / 2.0], key_size: [at.width, at.height], age: FIRST_AGE + n as f32 * FRAME, released: -1.0 }
            })
            .collect();
        let mut runs = [(Driver::Ours, &mut ours), (Driver::Arms, &mut arms)];
        // Neither always goes second.
        if n % 2 == 1 {
            runs.reverse();
        }
        for (driver, run) in runs {
            watch.counters.take()?;
            let started = Instant::now();
            draw(gpu, layer, drawers, driver, n as usize % BUFFERS, &pressed, clock)?;
            let took = started.elapsed();
            let sample = watch.counters.take()?;
            if n >= WARM_UP {
                run.times.push(took);
                run.samples.push(sample);
                run.clocks.push(watch.clock_mhz()?);
            }
        }
    }
    let last = (WARM_UP + COUNTED - 1) as usize % BUFFERS;
    let found = layer.compare(gpu, last)?;
    let (x, y) = found.at(layer.size.0);
    println!("{case}, pixels against ARM's: {found}, at {x},{y}");
    let frame = middle(ours.times.clone()).context("nothing was counted")?;
    let mut idle = Run::default();
    for _ in 0..COUNTED {
        watch.counters.take()?;
        sleep(frame);
        idle.samples.push(watch.counters.take()?);
        idle.clocks.push(watch.clock_mhz()?);
    }
    report(case, [&ours, &arms, &idle])
}

/// Draws `presses` over the whole of buffer `index`, cleared first, with `driver`, and waits for the GPU.
fn draw(gpu: &Gpu, layer: &Layer, drawers: &mut Drawers, driver: Driver, index: usize, presses: &[PressValues], clock: Clock) -> Result<()> {
    let whole = Rect::of_size(layer.size);
    match driver {
        Driver::Ours => {
            let shown: Vec<(Rect, PressValues)> = presses.iter().map(|&press| (whole, press)).collect();
            let murrine = drawers.ours.take().context("Murrine failed on an earlier frame")?;
            let (murrine, _fence) = murrine.redraw(index, &shown, &[whole], clock, &Values::new(), false)?;
            drawers.ours = Some(murrine.finish()?);
        }
        Driver::Arms => {
            let framebuffer = layer.targets.get(index).with_context(|| format!("there's no target {index}"))?.framebuffer;
            let target = GlLayer { framebuffer, size: layer.size };
            let (gl, area) = (&gpu.gl, [0, 0, layer.size.0 as i32, layer.size.1 as i32]);
            // SAFETY: the context is current, and the framebuffer is its own, live and the layer's size.
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                for press in presses {
                    drawers.arms.draw_press(gl, &target, area, press, clock, &Values::new())?;
                }
                gl.finish();
            }
        }
    }
    Ok(())
}

fn report(case: &str, runs: [&Run; 3]) -> Result<()> {
    let spans = runs.map(|run| middle(run.samples.iter().map(|sample| sample.nanoseconds / 1000).collect()));
    println!("{case}, SAMPLE_MICROSECONDS: {}", columns(spans));
    for counter in G52 {
        let values = runs.map(|run| run.samples.iter().map(|sample| sample.get(counter)).collect::<Result<Vec<_>>>().map(middle));
        let [ours, arms, idle] = values;
        println!("{case}, {}: {}", counter.name, columns([ours?, arms?, idle?]));
    }
    println!("{case}, CLOCK_MHZ: {}", columns(runs.map(|run| middle(run.clocks.clone()))));
    println!("{case}, FRAME_MICROSECONDS: {}", columns(runs.map(|run| middle(run.times.clone()).map(|time| time.as_micros()))));
    Ok(())
}
