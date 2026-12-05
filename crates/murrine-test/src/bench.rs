//! Times each canvas with Murrine and ARM's driver, off-screen. Both draw the same frames, with the same
//! clock and inputs, one after the other, and each waits for the GPU. The live display still shares it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::gpu::Gpu;
use glassdeck_gpu::live::{ARMS, GpuDriver, MURRINE};
use glassdeck_package::Board;

use crate::live_canvas::{BUFFERS, FRAME_SECONDS, START, open};

/// Not timed: the first frames compile shaders and fill caches.
const WARM_UP: usize = 3;
const TIMED: usize = 9;

pub fn run(folder: &Path) -> Result<()> {
    let gpu = Gpu::open()?;
    for board in boards(folder)? {
        bench(&gpu, &board).with_context(|| format!("timing {}", board.display()))?;
    }
    Ok(())
}

pub fn boards(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?;
    let mut boards: Vec<PathBuf> = entries.map(|entry| Ok(entry?.path())).collect::<Result<_>>()?;
    boards.retain(|path| path.extension().is_some_and(|extension| extension == "board"));
    boards.sort();
    ensure!(!boards.is_empty(), "there are no boards in {}", folder.display());
    Ok(boards)
}

pub fn middle<T: Ord + Copy>(mut values: Vec<T>) -> Option<T> {
    values.sort();
    values.get(values.len() / 2).copied()
}

fn bench(gpu: &Gpu, board: &Path) -> Result<()> {
    let package = Board::open(board)?;
    let mut ours = open(gpu, &package, false, GpuDriver::Murrine)?;
    let mut arms = open(gpu, &package, false, GpuDriver::Arms)?;
    let (mut our_times, mut arms_times) = (Vec::new(), Vec::new());
    for n in 0..WARM_UP + TIMED {
        let seconds = START + n as f32 * FRAME_SECONDS;
        let mut runs = [(&mut ours, &mut our_times), (&mut arms, &mut arms_times)];
        // Neither always goes second.
        if n % 2 == 1 {
            runs.reverse();
        }
        for (canvas, times) in runs {
            if let Some(took) = canvas.draw(gpu, n % BUFFERS, seconds)?
                && n >= WARM_UP
            {
                times.push(took);
            }
        }
        ensure!((ours.driver(), arms.driver()) == (MURRINE, ARMS), "frame {n} was drawn with {} and {}", ours.driver(), arms.driver());
    }
    let name = board.file_stem().context("a canvas has no name")?.to_string_lossy();
    println!("{name}: ours {}; ARM's {}", Summary::of(our_times), Summary::of(arms_times));
    Ok(())
}

struct Summary(Vec<Duration>);

impl Summary {
    fn of(mut times: Vec<Duration>) -> Self {
        times.sort();
        Self(times)
    }
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        match self.0.as_slice() {
            [] => write!(f, "drew nothing after its first frames"),
            times @ [fastest, .., slowest] => {
                let middle = times[times.len() / 2];
                write!(f, "{:.1} ms ({:.1} to {:.1}, {} frames)", ms(middle), ms(*fastest), ms(*slowest), times.len())
            }
            [only] => write!(f, "{:.1} ms (1 frame)", ms(*only)),
        }
    }
}
