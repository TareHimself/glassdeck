//! Counts what the GPU does for each canvas's frames, with Murrine and ARM's driver. The counters cover the
//! whole GPU, so they also count the live display's work. "Idle" is as long as our typical frame, but we
//! draw nothing, so it shows how much of the rest that could be.

use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::gpu::Gpu;
use glassdeck_gpu::live::{ARMS, GpuDriver, MURRINE};
use murrine::CounterReader;
use murrine::counters::{G52, Sample};
use glassdeck_package::Board;

use crate::bench::{boards, middle};
use crate::live_canvas::{BUFFERS, FRAME_SECONDS, START, open};

/// Not counted: the first frames compile shaders and fill caches.
const WARM_UP: usize = 3;
const COUNTED: usize = 9;

pub fn run(folder: &Path) -> Result<()> {
    let gpu = Gpu::open()?;
    let mut counters = CounterReader::start()?;
    println!("canvas, counter: ours; ARM's; idle (medians of {COUNTED})");
    for board in boards(folder)? {
        count(&gpu, &mut counters, &board).with_context(|| format!("counting {}", board.display()))?;
    }
    Ok(())
}

#[derive(Default)]
struct Run {
    times: Vec<Duration>,
    samples: Vec<Sample>,
}

fn count(gpu: &Gpu, counters: &mut CounterReader, board: &Path) -> Result<()> {
    let package = Board::open(board)?;
    let mut ours = open(gpu, &package, false, GpuDriver::Murrine)?;
    let mut arms = open(gpu, &package, false, GpuDriver::Arms)?;
    let (mut our_run, mut arms_run) = (Run::default(), Run::default());
    for n in 0..WARM_UP + COUNTED {
        let seconds = START + n as f32 * FRAME_SECONDS;
        let mut runs = [(&mut ours, &mut our_run), (&mut arms, &mut arms_run)];
        // Neither always goes second.
        if n % 2 == 1 {
            runs.reverse();
        }
        for (canvas, run) in runs {
            counters.take()?;
            let took = canvas.draw(gpu, n % BUFFERS, seconds)?;
            let sample = counters.take()?;
            if let Some(took) = took
                && n >= WARM_UP
            {
                run.times.push(took);
                run.samples.push(sample);
            }
        }
        ensure!((ours.driver(), arms.driver()) == (MURRINE, ARMS), "frame {n} was drawn with {} and {}", ours.driver(), arms.driver());
    }
    let name = board.file_stem().context("a canvas has no name")?.to_string_lossy();
    let frame = middle(our_run.times.clone()).with_context(|| format!("{name} drew nothing after its first frames"))?;
    let mut idle = Vec::new();
    for _ in 0..COUNTED {
        counters.take()?;
        sleep(frame);
        idle.push(counters.take()?);
    }
    let micros = |run: &Run| middle(run.times.clone()).map(|time| time.as_micros());
    let spans = [&our_run.samples, &arms_run.samples, &idle].map(|samples| middle(samples.iter().map(|s| s.nanoseconds / 1000).collect()));
    println!("{name}, SAMPLE_MICROSECONDS: {}", columns(spans));
    for counter in G52 {
        let values = [&our_run.samples, &arms_run.samples, &idle]
            .map(|samples| samples.iter().map(|sample| sample.get(counter)).collect::<Result<Vec<_>>>().map(middle));
        let [ours, arms, idle] = values;
        println!("{name}, {}: {}", counter.name, columns([ours?, arms?, idle?]));
    }
    println!("{name}, FRAME_MICROSECONDS: {}", columns([micros(&our_run), micros(&arms_run), None]));
    Ok(())
}

pub(crate) fn columns<T: std::fmt::Display>(values: [Option<T>; 3]) -> String {
    values.map(|value| value.map_or("none".into(), |value| value.to_string())).join("; ")
}
