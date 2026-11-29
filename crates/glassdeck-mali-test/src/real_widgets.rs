//! Draws glassdeck-gpu's captured widgets with its painter for our driver, and compares them with the GL
//! painter's pictures of them. Then it redraws only what changes in a stack of them that overlap, and
//! compares that with redrawing all of it.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::widgets::mali::MaliPainter;
use glassdeck_gpu::widgets::plan::Scene;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_mali::Kbase;
use glassdeck_widget::Shape;

use crate::checks;
use crate::widgets::{Target, compare};

/// Each draw's atoms have finished before the next, so they can have the same numbers.
const ATOM: u8 = 1;
/// The second round should find every picture already uploaded.
const ROUNDS: u32 = 2;
/// The most that any widget scene but `paths` is allowed
const TOLERANCE: u8 = 5;

struct CaptureFile {
    name: &'static str,
    shapes: &'static [u8],
    reference: &'static [u8],
}

macro_rules! capture {
    ($name:literal) => {
        CaptureFile {
            name: $name,
            shapes: include_bytes!(concat!("../../glassdeck-gpu/testdata/captures/", $name, ".msgpack")),
            reference: include_bytes!(concat!("../../glassdeck-gpu/testdata/captures/", $name, ".rgba")),
        }
    };
}

const CAPTURES: [CaptureFile; 9] = [
    capture!("clock"),
    capture!("cpu-meter"),
    capture!("now-playing"),
    capture!("pomodoro"),
    capture!("weather"),
    capture!("world-clock"),
    capture!("groups"),
    capture!("turned"),
    capture!("wide"),
];

/// The size, whether it's turned, and captures from the bottom one to the top, each with where its top
/// left goes
type Stack = ((u32, u32), bool, Vec<(String, (u32, u32))>);

const STACK: &[u8] = include_bytes!("../../glassdeck-gpu/testdata/captures/stack.msgpack");
const STACK_REFERENCE: &[u8] = include_bytes!("../../glassdeck-gpu/testdata/captures/stack.rgba");

enum Change {
    /// A layer, a capture, and where its top left goes
    Put(u32, &'static str, (u32, u32)),
    Remove(u32),
}
use Change::{Put, Remove};

/// What changes in the stack, and then which buffer is drawn
const UPDATES: [(&[Change], usize); 14] = [
    (&[Put(3, "clock", (250, 40))], 0),
    (&[Put(3, "clock", (250, 40))], 1),
    // It's under four others.
    (&[Put(0, "weather", (10, 10))], 0),
    (&[Put(2, "cpu-meter", (30, 170)), Put(3, "clock", (250, 40))], 0),
    (&[Put(5, "pomodoro", (400, 190))], 0),
    // This buffer missed four updates.
    (&[], 1),
    (&[Remove(1)], 1),
    (&[Put(1, "world-clock", (200, 100)), Put(4, "groups", (101, 77))], 0),
    (&[Put(0, "now-playing", (190, 178)), Put(4, "groups", (100, 77))], 0),
    (&[Put(9, "weather", (33, 41))], 1),
    (&[Remove(9), Remove(0), Put(7, "groups", (320, 240))], 0),
    (&[Remove(2), Remove(3), Remove(5)], 1),
    (&[Remove(1), Remove(4), Remove(7)], 0),
    (&[], 1),
];

struct Capture {
    name: &'static str,
    area: [u32; 2],
    origin: (f32, f32),
    turned: bool,
    shapes: Vec<Shape>,
    reference: Vec<u32>,
}

impl Capture {
    fn read(file: &CaptureFile) -> Result<Self> {
        let value = rmpv::decode::read_value(&mut &file.shapes[..])?;
        let ((width, height), origin, turned, shapes): ((u32, u32), _, _, _) =
            rmpv::ext::from_value(value)?;
        let reference = picture(file.reference, [width, height])?;
        Ok(Self { name: file.name, area: [width, height], origin, turned, shapes, reference })
    }

    /// Its shapes, where its widget's top left goes to `at`
    fn at(&self, (x, y): (u32, u32)) -> (Rect, Vec<Shape>) {
        let [w, h] = self.area;
        let (left, top) = self.origin;
        (Rect { x, y, w: w - 2 * left as u32, h: h - 2 * top as u32 }, self.shapes.clone())
    }
}

fn picture(rgba: &[u8], [width, height]: [u32; 2]) -> Result<Vec<u32>> {
    let (pixels, rest) = rgba.as_chunks::<4>();
    ensure!(
        rest.is_empty() && pixels.len() == (width * height) as usize,
        "its picture isn't {width}x{height}"
    );
    Ok(pixels.iter().copied().map(u32::from_le_bytes).collect())
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let mut captures = Vec::new();
    for file in &CAPTURES {
        captures.push(Capture::read(file).with_context(|| format!("reading {}", file.name))?);
    }
    let mut painter = MaliPainter::new(gpu)?;
    let mut failed = Vec::new();
    for round in 1..=ROUNDS {
        for capture in &captures {
            let passed = draw(gpu, &mut painter, capture)
                .with_context(|| format!("drawing {}, round {round}", capture.name))?;
            if !passed {
                failed.push(format!("{} (round {round})", capture.name));
            }
        }
    }
    let nothing = Capture {
        name: "nothing",
        area: [100, 50],
        origin: (0.0, 0.0),
        turned: false,
        shapes: Vec::new(),
        reference: vec![0; 100 * 50],
    };
    if !draw(gpu, &mut painter, &nothing).context("drawing nothing")? {
        failed.push(nothing.name.into());
    }
    ensure!(failed.is_empty(), "these are wrong: {}", failed.join(", "));
    println!("milestone 4, real widgets: PASS");
    redraw_changes(gpu, &mut painter, &captures)
}

fn redraw_changes(gpu: &Kbase, painter: &mut MaliPainter, captures: &[Capture]) -> Result<()> {
    let capture = |name: &str| {
        captures.iter().find(|capture| capture.name == name).with_context(|| format!("there's no {name}"))
    };
    let (size, turned, widgets): Stack =
        rmpv::ext::from_value(rmpv::decode::read_value(&mut &STACK[..])?)?;
    let area = [size.0, size.1];
    let everything = [Rect::of_size(size)];
    let mut screen = Screen::new(size);
    for (layer, (name, at)) in (0..).zip(&widgets) {
        let (at, shapes) = capture(name)?.at(*at);
        screen.put(layer, at, shapes)?;
    }

    // These start out as garbage, like the display's.
    let buffers = [Target::new(gpu, area)?, Target::new(gpu, area)?];
    for (index, buffer) in buffers.iter().enumerate() {
        let stale = screen.take_stale(index)?;
        ensure!(stale == everything, "a new buffer should lack everything, not {stale:?}");
        submit(gpu, painter, &screen.scenes(), &stale, turned, buffer)?;
        let found = compare(buffer, area, &picture(STACK_REFERENCE, area)?, TOLERANCE);
        println!("a stack of {} widgets, buffer {index}: {found}", widgets.len());
        ensure!(found.passed(), "buffer {index} is wrong");
    }
    println!("milestone 4, overlapping widgets: PASS");

    let mut redrawn = 0;
    for (step, (changes, index)) in UPDATES.iter().enumerate() {
        for change in *changes {
            match *change {
                Put(layer, name, at) => {
                    let (at, shapes) = capture(name)?.at(at);
                    screen.put(layer, at, shapes)?;
                }
                Remove(layer) => screen.remove(layer),
            }
        }
        let stale = screen.take_stale(*index)?;
        let pixels: u64 = stale.iter().map(|part| part.pixels()).sum();
        let part = submit(gpu, painter, &screen.scenes(), &stale, turned, &buffers[*index])?;

        let full = Target::new(gpu, area)?;
        let all = submit(gpu, painter, &screen.scenes(), &everything, turned, &full)?;
        let found = compare(&buffers[*index], area, &full.pixels(), 0);
        println!(
            "update {step}, buffer {index}: {} parts, {}% of the pixels, {part}; all of it: {all}; {found}",
            stale.len(),
            pixels * 100 / everything[0].pixels()
        );
        ensure!(found.passed(), "update {step} isn't the same as redrawing everything");
        redrawn += pixels;
    }
    let share = redrawn * 100 / (everything[0].pixels() * UPDATES.len() as u64);
    ensure!(share < 100, "it redrew {share}% of the pixels");
    println!("milestone 4, redrawing only what changes: PASS");
    Ok(())
}

struct Timing {
    jobs: usize,
    recorded: Duration,
    finished: Duration,
}

impl std::fmt::Display for Timing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Self { jobs, recorded, finished } = self;
        write!(f, "{jobs} jobs, recorded in {recorded:?}, fence after {finished:?}")
    }
}

/// Redraws `parts` of `target`, and waits for every job.
fn submit(
    gpu: &Kbase,
    painter: &mut MaliPainter,
    scenes: &[Scene],
    parts: &[Rect],
    turned: bool,
    target: &Target,
) -> Result<Timing> {
    let started = Instant::now();
    // SAFETY: the last call took every event of its jobs, or exited. `target` and `painter` are kept
    // and left alone until this one has too.
    let work = unsafe { painter.record(scenes, parts, turned, &target.image, ATOM) }?;
    let recorded = started.elapsed();
    if !work.is_empty() {
        let fence_atom = ATOM + work.len() as u8;
        // SAFETY: as above, and any error before every event below exits.
        let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
        checks::or_exit(fence.wait(checks::EVENT_WAIT));
        let finished = started.elapsed();
        checks::take_events(gpu, ATOM, fence_atom)?;
        return Ok(Timing { jobs: work.len(), recorded, finished });
    }
    Ok(Timing { jobs: 0, recorded, finished: recorded })
}

fn draw(gpu: &Kbase, painter: &mut MaliPainter, capture: &Capture) -> Result<bool> {
    let Capture { name, area, origin, turned, shapes, reference } = capture;
    let target = Target::new(gpu, *area)?;
    let clip = Rect::of_size((area[0], area[1]));
    let scene = Scene { shapes, origin: *origin, clip };
    let timing = submit(gpu, painter, &[scene], &[clip], *turned, &target)?;
    let found = compare(&target, *area, reference, TOLERANCE);
    println!("{name}: {timing}, {found}: {}", if found.passed() { "PASS" } else { "FAIL" });
    Ok(found.passed())
}
