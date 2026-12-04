//! Times key effects off-screen at two layer sizes: half the panel's, as the keyboard draws them, and the
//! panel's own. Each draws the same presses on the same 60 fps clock with the key effect layer's own
//! painter, and each frame waits for the GPU. The live display still shares it.

use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::effect_layer::{LayerEffect, Painter};
use glassdeck_gpu::gpu::{BufferFormat, DisplayBuffer, Gpu};
use glassdeck_gpu::key_effects::{Presses, board_keys};
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_layout::Variant;
use glassdeck_package::{EffectArea, PANEL};

use crate::bench::middle;

pub const FOLDER: &str = "/usr/lib/murrine-test/effects";
const SCALES: [f32; 2] = [0.5, 1.0];
const BUFFERS: usize = 3;
const FRAME: Duration = Duration::from_micros(16_667);
/// Long enough for every effect to finish after its last key comes up
const MOST_FRAMES: u32 = 180;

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

/// One timed run: each drawn frame's time, the part of it before drawing, and the pixels redrawn.
#[derive(Default)]
struct Timed {
    frames: Vec<Duration>,
    placing: Vec<Duration>,
    pixels: u64,
}

pub fn run(folder: &Path) -> Result<()> {
    let gpu = Gpu::open()?;
    for board in boards(folder)? {
        let name = board.file_stem().context("an effect has no name")?.to_string_lossy().into_owned();
        bench(&gpu, &board, &name, None).with_context(|| format!("timing {name}"))?;
        if matches!(LayerEffect::open(&board, Variant::Ansi, 0.5)?, LayerEffect::Shader { .. }) {
            bench(&gpu, &board, &format!("{name} on the whole board"), Some(EffectArea::Board)).with_context(|| format!("timing {name} on the whole board"))?;
        }
    }
    Ok(())
}

fn boards(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?;
    let mut boards: Vec<PathBuf> = entries.map(|entry| Ok(entry?.path())).collect::<Result<_>>()?;
    boards.retain(|path| path.extension().is_some_and(|extension| extension == "board"));
    boards.sort();
    ensure!(!boards.is_empty(), "there are no key effects in {}", folder.display());
    Ok(boards)
}

fn bench(gpu: &Gpu, board: &Path, name: &str, area: Option<EffectArea>) -> Result<()> {
    let (keys, _) = board_keys(Variant::Ansi, 1.0);
    for scenario in scenarios(keys.len()) {
        let mut line = format!("{name}, {}:", scenario.name);
        for scale in SCALES {
            let size = ((f32::from(PANEL.0) * scale).round() as u32, (f32::from(PANEL.1) * scale).round() as u32);
            let mut effect = LayerEffect::open(board, Variant::Ansi, scale)?;
            if let (Some(area), LayerEffect::Shader { files, .. }) = (area, &mut effect) {
                files.details.area = area;
            }
            let buffers = (0..BUFFERS).map(|_| gpu.plain(size.0, size.1, BufferFormat::Argb8888)).collect::<Result<Vec<_>>>()?;
            let buffers: [DisplayBuffer; BUFFERS] = buffers.try_into().map_err(|_| anyhow::anyhow!("there aren't {BUFFERS} buffers"))?;
            let mut painter = Painter::open(effect, buffers.each_ref().map(|buffer| (buffer.dma_buf.as_fd(), buffer.layout)), size)?;
            play(&mut painter, &scenario, &keys, size)?;
            let timed = play(&mut painter, &scenario, &keys, size)?;
            line.push_str(&format!(" {} at {}x{}: {};", if scale < 1.0 { "half" } else { "full" }, size.0, size.1, describe(&timed)));
        }
        println!("{line}");
    }
    Ok(())
}

fn play(painter: &mut Painter, scenario: &Scenario, keys: &[glassdeck_widget::Area], size: (u32, u32)) -> Result<Timed> {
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
        let begun = Instant::now();
        painter.place(&mut presses, &mut screen, now, size)?;
        let stale = screen.take_stale(index)?;
        if stale.is_empty() {
            continue;
        }
        let placed = begun.elapsed();
        painter.redraw(&mut screen, &presses, index, &stale, now, size, false)?;
        timed.frames.push(begun.elapsed());
        timed.placing.push(placed);
        timed.pixels += stale.iter().map(|rect| u64::from(rect.w) * u64::from(rect.h)).sum::<u64>();
    }
    Ok(timed)
}

fn describe(timed: &Timed) -> String {
    let ms = |time: Option<Duration>| time.map_or("-".into(), |time| format!("{:.2} ms", time.as_secs_f64() * 1000.0));
    let worst = timed.frames.iter().max().copied();
    format!(
        "{} frames, {} each (worst {}), {} of it placing presses, {:.1} Mpx redrawn",
        timed.frames.len(),
        ms(middle(timed.frames.clone())),
        ms(worst),
        ms(middle(timed.placing.clone())),
        timed.pixels as f64 / 1e6
    )
}
