//! Times key effects off-screen at two layer sizes: half the panel's, as the keyboard draws them, and the
//! panel's own. Each draws the same presses on the same 60 fps clock with the key effect layer's own
//! painter, and each frame waits for the GPU. Every frame also reads the GPU's clock and counters, which
//! cover the whole GPU, so the live display's work is in them too: "idle" measures that on its own.

use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::effect_layer::{LayerEffect, Painter};
use glassdeck_gpu::gpu::{BufferFormat, DisplayBuffer, Gpu};
use glassdeck_gpu::key_effects::{Presses, board_keys};
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_layout::Variant;
use glassdeck_package::{EffectArea, PANEL};
use glassdeck_platform::{LocalMachine, Machine};
use murrine::CounterReader;
use murrine::counters::{Counter, G52, Sample};

use crate::bench::middle;

pub const FOLDER: &str = "/usr/lib/murrine-test/effects";
const SCALES: [f32; 2] = [0.5, 1.0];
const BUFFERS: usize = 3;
const FRAME: Duration = Duration::from_micros(16_667);
/// Long enough for every effect to finish after its last key comes up
const MOST_FRAMES: u32 = 180;
const IDLE_SAMPLES: usize = 30;

/// Keys going down and up, by frame.
struct Scenario {
    name: &'static str,
    /// Which key (of the board's, in layout order), the frame it goes down and the frame it comes up
    presses: Vec<(usize, u32, u32)>,
}

fn scenarios(keys: usize) -> [Scenario; 2] {
    let typing = (0..8).map(|n| (keys * (2 * n + 1) / 16, n as u32 * 3, n as u32 * 3 + 6)).collect();
    [Scenario { name: "1 key", presses: vec![(keys / 2, 0, 8)] }, Scenario { name: "8 keys typed", presses: typing }]
}

/// What a timed run saw, a value per drawn frame.
#[derive(Default)]
struct Timed {
    frames: Vec<Duration>,
    placing: Vec<Duration>,
    pixels: u64,
    samples: Vec<Sample>,
    /// The GPU's clock after each frame, in MHz, as its devfreq governor set it
    clocks: Vec<u32>,
}

/// What the bench reads beside the time.
pub(crate) struct Watch {
    pub(crate) counters: CounterReader,
    machine: LocalMachine,
}

impl Watch {
    pub(crate) fn start() -> Result<Self> {
        Ok(Self { counters: CounterReader::start()?, machine: LocalMachine::new()? })
    }

    pub(crate) fn clock_mhz(&mut self) -> Result<u32> {
        let gpu = self.machine.gpu().context("this machine reports no GPU")?;
        Ok(gpu.clock_mhz.context("the GPU's devfreq has no clock")?.round() as u32)
    }
}

fn counter(name: &str) -> Result<Counter> {
    G52.iter().copied().find(|counter| counter.name == name).with_context(|| format!("there's no {name} counter"))
}

pub fn run(folder: &Path) -> Result<()> {
    let gpu = Gpu::open()?;
    let mut watch = Watch::start()?;
    println!("Per drawn frame, medians: time (worst), the time before drawing, GPU busy (GPU_ACTIVE at the clock), clock, shader instructions, memory beats read and written");
    for board in boards(folder)? {
        let name = board.file_stem().context("an effect has no name")?.to_string_lossy().into_owned();
        bench(&gpu, &mut watch, &board, &name, None).with_context(|| format!("timing {name}"))?;
        if matches!(LayerEffect::open(&board, Variant::Ansi, 0.5)?, LayerEffect::Shader { .. }) {
            bench(&gpu, &mut watch, &board, &format!("{name} on the whole board"), Some(EffectArea::Board)).with_context(|| format!("timing {name} on the whole board"))?;
        }
    }
    idle(&mut watch)
}

pub(crate) fn boards(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?;
    let mut boards: Vec<PathBuf> = entries.map(|entry| Ok(entry?.path())).collect::<Result<_>>()?;
    boards.retain(|path| path.extension().is_some_and(|extension| extension == "board"));
    boards.sort();
    ensure!(!boards.is_empty(), "there are no key effects in {}", folder.display());
    Ok(boards)
}

fn bench(gpu: &Gpu, watch: &mut Watch, board: &Path, name: &str, area: Option<EffectArea>) -> Result<()> {
    let (keys, _) = board_keys(Variant::Ansi, 1.0);
    for scenario in scenarios(keys.len()) {
        for scale in SCALES {
            let size = ((f32::from(PANEL.0) * scale).round() as u32, (f32::from(PANEL.1) * scale).round() as u32);
            let mut effect = LayerEffect::open(board, Variant::Ansi, scale)?;
            if let (Some(area), LayerEffect::Shader { files, .. }) = (area, &mut effect) {
                files.details.area = area;
            }
            let buffers = (0..BUFFERS).map(|_| gpu.plain(size.0, size.1, BufferFormat::Argb8888)).collect::<Result<Vec<_>>>()?;
            let buffers: [DisplayBuffer; BUFFERS] = buffers.try_into().map_err(|_| anyhow::anyhow!("there aren't {BUFFERS} buffers"))?;
            let mut painter = Painter::open(effect, buffers.each_ref().map(|buffer| (buffer.dma_buf.as_fd(), buffer.layout)), size)?;
            play(&mut painter, watch, &scenario, &keys, size)?;
            let timed = play(&mut painter, watch, &scenario, &keys, size)?;
            let half = if scale < 1.0 { "half" } else { "full" };
            println!("{name}, {}, {half} at {}x{}: {}", scenario.name, size.0, size.1, describe(&timed)?);
        }
    }
    Ok(())
}

fn play(painter: &mut Painter, watch: &mut Watch, scenario: &Scenario, keys: &[glassdeck_widget::Area], size: (u32, u32)) -> Result<Timed> {
    let mut presses = Presses::new(painter.lifetime());
    let mut screen = Screen::with_buffers(size, BUFFERS);
    let last_up = scenario.presses.iter().map(|&(_, _, up)| up).max().unwrap_or(0);
    let start = Instant::now();
    let mut timed = Timed::default();
    for n in 0..MOST_FRAMES {
        let now = start + FRAME * n;
        for &(key, down, up) in &scenario.presses {
            let at = keys[key];
            if n == down {
                presses.down(key as u16, [at.x, at.y, at.w, at.h].map(|side| side.round() as u16), now);
            }
            if n == up {
                presses.up(key as u16, now);
            }
        }
        for finished in presses.tick(now) {
            screen.remove(finished);
        }
        if presses.is_empty() && n > last_up {
            break;
        }
        let index = n as usize % BUFFERS;
        watch.counters.take()?;
        let begun = Instant::now();
        painter.place(&mut presses, &mut screen, now, size)?;
        let stale = screen.take_stale(index)?;
        if stale.is_empty() {
            continue;
        }
        let placed = begun.elapsed();
        painter.redraw(&mut screen, &presses, index, &stale, now, size, false)?;
        let took = begun.elapsed();
        timed.samples.push(watch.counters.take()?);
        timed.clocks.push(watch.clock_mhz()?);
        timed.frames.push(took);
        timed.placing.push(placed);
        timed.pixels += stale.iter().map(|rect| u64::from(rect.w) * u64::from(rect.h)).sum::<u64>();
    }
    Ok(timed)
}

/// The live display's GPU work on its own, in samples as long as a typical effect frame.
fn idle(watch: &mut Watch) -> Result<()> {
    let mut timed = Timed::default();
    for _ in 0..IDLE_SAMPLES {
        watch.counters.take()?;
        sleep(Duration::from_millis(5));
        timed.samples.push(watch.counters.take()?);
        timed.clocks.push(watch.clock_mhz()?);
        timed.frames.push(Duration::from_millis(5));
        timed.placing.push(Duration::ZERO);
    }
    println!("idle, 5 ms samples: {}", describe(&timed)?);
    Ok(())
}

fn describe(timed: &Timed) -> Result<String> {
    let ms = |time: Option<Duration>| time.map_or("-".into(), |time| format!("{:.2} ms", time.as_secs_f64() * 1000.0));
    let of = |name: &str| -> Result<Vec<u64>> {
        let counter = counter(name)?;
        timed.samples.iter().map(|sample| sample.get(counter)).collect()
    };
    let busy: Vec<Duration> = of("GPU_ACTIVE")?
        .into_iter()
        .zip(&timed.clocks)
        .map(|(cycles, &mhz)| Duration::from_nanos(cycles * 1000 / u64::from(mhz.max(1))))
        .collect();
    let (lowest, highest) = (timed.clocks.iter().min(), timed.clocks.iter().max());
    let count = |name: &str| -> Result<String> { Ok(middle(of(name)?).map_or("-".into(), |value| format!("{:.2} M", value as f64 / 1e6))) };
    Ok(format!(
        "{} frames, {} (worst {}), {} before drawing, GPU busy {}, clock {} MHz ({} to {}), {} instructions, {} beats read, {} written, {:.1} Mpx redrawn",
        timed.frames.len(),
        ms(middle(timed.frames.clone())),
        ms(timed.frames.iter().max().copied()),
        ms(middle(timed.placing.clone())),
        ms(middle(busy)),
        middle(timed.clocks.clone()).map_or("-".into(), |mhz| mhz.to_string()),
        lowest.map_or("-".into(), u32::to_string),
        highest.map_or("-".into(), u32::to_string),
        count("EXEC_INSTR_COUNT")?,
        count("L2_EXT_READ_BEATS")?,
        count("L2_EXT_WRITE_BEATS")?,
        timed.pixels as f64 / 1e6
    ))
}
