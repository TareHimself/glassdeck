//! Draws glassdeck-gpu's captured widgets with its painter for our driver, and compares them with the GL
//! painter's pictures of them.

use std::time::Instant;

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::widgets::mali::MaliPainter;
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
        let (pixels, rest) = file.reference.as_chunks::<4>();
        ensure!(
            rest.is_empty() && pixels.len() == (width * height) as usize,
            "its picture isn't {width}x{height}"
        );
        let reference = pixels.iter().copied().map(u32::from_le_bytes).collect();
        Ok(Self { name: file.name, area: [width, height], origin, turned, shapes, reference })
    }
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
    Ok(())
}

fn draw(gpu: &Kbase, painter: &mut MaliPainter, capture: &Capture) -> Result<bool> {
    let Capture { name, area, origin, turned, shapes, reference } = capture;
    let target = Target::new(gpu, *area)?;
    let started = Instant::now();
    // SAFETY: the last draw took every event of its jobs, or exited. `target` and `painter` are kept
    // and left alone until this one has too.
    let work = unsafe { painter.record(shapes, *origin, *turned, &target.image, ATOM) }?;
    let recorded = started.elapsed();
    let fence_atom = ATOM + work.len() as u8;
    // SAFETY: as above, and any error before every event below exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    let finished = started.elapsed();
    let found = compare(&target, *area, reference, TOLERANCE);
    checks::take_events(gpu, ATOM, fence_atom)?;

    println!(
        "{name}: {} jobs, recorded in {recorded:?}, fence after {finished:?}, {found}: {}",
        work.len(),
        if found.passed() { "PASS" } else { "FAIL" }
    );
    Ok(found.passed())
}
