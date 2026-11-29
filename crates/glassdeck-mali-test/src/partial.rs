//! Replaces parts of an image, one pass each, and checks that every other pixel is left alone. Each
//! pass draws past all its edges, so only its area can stop it. Then it checks that a pass's draws
//! go on top of each other in order.

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, Image};
use glassdeck_mali::pass::{Draw, Pass, Recorder};
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;
use glassdeck_mali::{Frame, Kbase, Memory, Work};

use crate::checks::{self, HEIGHT, ROWS, STRIDE, WIDTH};

/// Each batch's atoms have finished before the next, so they can have the same numbers.
const ATOM: u8 = 1;
const FRAME_PAGES: usize = 1024;
const ORDERED_DRAWS: u32 = 60;
const ORDERED_FRAMES: u32 = 20;
/// How many times over every third draw has its rectangle, so the next one could get ahead of it
const COPIES: usize = 50;

/// The first and last pixels to replace
type Corners = ([u32; 2], [u32; 2]);

const BATCHES: [(&str, &[Corners]); 5] = [
    ("part of some tiles", &[([37, 21], [149, 97])]),
    ("single pixels", &[([0, 0], [0, 0]), ([31, 32], [31, 32]), ([100, 63], [100, 63])]),
    (
        "areas side by side",
        &[([10, 10], [52, 40]), ([53, 10], [90, 40]), ([10, 41], [90, 71]), ([91, 10], [91, 71])],
    ),
    (
        "the image's edges",
        &[
            ([0, 0], [WIDTH - 1, 2]),
            ([0, HEIGHT - 3], [WIDTH - 1, HEIGHT - 1]),
            ([0, 50], [4, 60]),
            ([WIDTH - 5, 50], [WIDTH - 1, 60]),
        ],
    ),
    ("overlapping areas, the last on top", &[([60, 20], [160, 100]), ([90, 50], [190, 110])]),
];

pub fn run(gpu: &Kbase) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/triangle.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.frag.bin"),
    )?;
    let recorder = Recorder::new(gpu, program)?;
    let mut frame = Frame::new(gpu, FRAME_PAGES)?;
    let mut pixels = gpu.alloc(((STRIDE * ROWS) as usize).div_ceil(4096))?;
    // Every old pixel is different, so one that moves or changes shows up.
    let mut expected: Vec<u32> = (0..STRIDE / 4 * ROWS).map(|i| 0x8000_0000 | i).collect();
    pixels.write_u32s(0, &expected);

    let mut shade = 0;
    for (name, areas) in BATCHES {
        let passes: Vec<(Corners, [u8; 4], [u8; 4])> = areas
            .iter()
            .map(|&area| {
                shade += 1;
                (area, [shade, 10, 20, 30], [200, shade, 100, 255])
            })
            .collect();
        draw(gpu, &recorder, &mut frame, &pixels, &passes).with_context(|| format!("replacing {name}"))?;
        for &(area, background, drawn) in &passes {
            replace(&mut expected, area, |x| if x < WIDTH / 2 { drawn } else { background });
        }
        check(&pixels, &expected).with_context(|| format!("replacing {name}"))?;
        println!("milestone 4, replacing {name}: PASS");
    }
    for seed in 0..ORDERED_FRAMES {
        draw_in_order(gpu, &recorder, &mut frame, &pixels, &mut expected, seed)
            .with_context(|| format!("drawing in order, frame {seed}"))?;
    }
    println!("milestone 4, {ORDERED_FRAMES} frames of {ORDERED_DRAWS} draws in order: PASS");
    Ok(())
}

/// Replaces part of the image with opaque draws that overlap, each in its own scissor.
fn draw_in_order(
    gpu: &Kbase,
    recorder: &Recorder,
    frame: &mut Frame,
    pixels: &Memory,
    expected: &mut [u32],
    seed: u32,
) -> Result<()> {
    const AREA: Corners = ([13, 7], [187, 111]);
    let background = [seed as u8, 1, 2, 3];
    // SAFETY: each frame takes every event of its jobs before the next.
    unsafe { frame.reset() };
    let image = Image::rgba8(pixels.gpu_address(0), WIDTH, HEIGHT, STRIDE)?;
    replace(expected, AREA, |_| background);

    let mut scissors = Vec::new();
    let mut roots = Vec::new();
    for i in 0..ORDERED_DRAWS {
        let place = i * 37 + seed * 11;
        let min = [place % (WIDTH - 60), place * 3 % (HEIGHT - 50)];
        let max = [min[0] + 20 + i % 40, min[1] + 15 + i % 35];
        let colour = [(i * 4) as u8, 255 - i as u8, seed as u8, 255];

        let copies = if i % 3 == 0 { COPIES } else { 1 };
        let data = frame.push_slice(&rectangle(1.5).repeat(copies))?.address();
        let mut root = vec![data as u32, (data >> 32) as u32];
        root.extend(colour.map(|channel| (f32::from(channel) / 255.0).to_bits()));
        roots.push((root, copies as u32 * 6));
        scissors.push(Area::new(&image, min, max)?);

        let inside = |i: usize| (min[i].max(AREA.0[i]), max[i].min(AREA.1[i]));
        let ((left, right), (top, bottom)) = (inside(0), inside(1));
        if left <= right && top <= bottom {
            replace(expected, ([left, top], [right, bottom]), |_| colour);
        }
    }
    let draws: Vec<Draw> = roots
        .iter()
        .zip(scissors)
        .map(|((root, vertices), scissor)| Draw {
            viewport: Area::all(&image),
            scissor,
            blending: Blending::Opaque,
            tables: None,
            root,
            vertices: *vertices,
        })
        .collect();
    let area = Area::new(&image, AREA.0, AREA.1)?;
    let work = recorder.record(frame, &Pass { image, area, background, draws: &draws })?.work(ATOM);
    submit(gpu, &work)?;
    check(pixels, expected)
}

/// Each pass clears its area, then draws a rectangle over the whole image's left half.
fn draw(
    gpu: &Kbase,
    recorder: &Recorder,
    frame: &mut Frame,
    pixels: &Memory,
    passes: &[(Corners, [u8; 4], [u8; 4])],
) -> Result<()> {
    // SAFETY: each batch takes every event of its jobs before the next.
    unsafe { frame.reset() };
    let image = Image::rgba8(pixels.gpu_address(0), WIDTH, HEIGHT, STRIDE)?;
    let mut work = Vec::new();
    for &((min, max), background, drawn) in passes {
        let data = frame.push_slice(&rectangle(0.0))?.address();
        let tint = drawn.map(|channel| (f32::from(channel) / 255.0).to_bits());
        let mut root = vec![data as u32, (data >> 32) as u32];
        root.extend(tint);
        let draw = Draw {
            viewport: Area::all(&image),
            scissor: Area::all(&image),
            blending: Blending::Opaque,
            tables: None,
            root: &root,
            vertices: 6,
        };
        let pass = Pass { image, area: Area::new(&image, min, max)?, background, draws: &[draw] };
        let first = ATOM + work.len() as u8;
        work.extend(recorder.record(frame, &pass)?.work(first));
    }
    submit(gpu, &work)
}

/// Waits for jobs that only use the recorder, frame and pixels, which its callers keep and leave alone.
fn submit(gpu: &Kbase, work: &[Work]) -> Result<()> {
    let fence_atom = ATOM + work.len() as u8;
    // SAFETY: what the jobs use stays mapped and untouched until every event below. Any error before
    // then exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    checks::take_events(gpu, ATOM, fence_atom)
}

/// Two white triangles in `triangle.slang`'s format, from past the image's left edge to `right`, where
/// 0 is its middle, and past its top and bottom
fn rectangle(right: f32) -> Vec<u32> {
    let (left, top, bottom) = (-1.5f32, -1.5f32, 1.5f32);
    [[left, top], [right, top], [left, bottom], [left, bottom], [right, top], [right, bottom]]
        .iter()
        .flat_map(|&[x, y]| [x, y, 1.0, 1.0, 1.0, 1.0])
        .map(f32::to_bits)
        .collect()
}

/// Each pixel's new colour depends only on its x.
fn replace(expected: &mut [u32], (min, max): Corners, colour: impl Fn(u32) -> [u8; 4]) {
    for y in min[1]..=max[1] {
        for x in min[0]..=max[0] {
            expected[(y * STRIDE / 4 + x) as usize] = u32::from_le_bytes(colour(x));
        }
    }
}

fn check(pixels: &Memory, expected: &[u32]) -> Result<()> {
    let row = STRIDE as usize / 4;
    let mut wrong = 0;
    for (i, &want) in expected.iter().enumerate() {
        let got = pixels.read_u32(i * 4);
        if got != want {
            if wrong < 8 {
                println!("({}, {}): {got:#010x}, expected {want:#010x}", i % row, i / row);
            }
            wrong += 1;
        }
    }
    ensure!(wrong == 0, "{wrong} pixels are wrong");
    Ok(())
}
