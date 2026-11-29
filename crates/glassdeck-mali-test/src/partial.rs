//! Replaces parts of an image, one pass each, and checks that every other pixel is left alone. Each
//! pass draws past all its edges, so only its area can stop it.

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, Image};
use glassdeck_mali::pass::{Draw, Pass, Recorder};
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;
use glassdeck_mali::{Frame, Kbase, Memory};

use crate::checks::{self, HEIGHT, ROWS, STRIDE, WIDTH};

/// Each batch's atoms have finished before the next, so they can have the same numbers.
const ATOM: u8 = 1;
const FRAME_PAGES: usize = 64;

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
            replace(&mut expected, area, background, drawn);
        }
        check(&pixels, &expected).with_context(|| format!("replacing {name}"))?;
        println!("milestone 4, replacing {name}: PASS");
    }
    Ok(())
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
        let data = frame.push_slice(&rectangle())?.address();
        let tint = drawn.map(|channel| (f32::from(channel) / 255.0).to_bits());
        let mut root = vec![data as u32, (data >> 32) as u32];
        root.extend(tint);
        let draw = Draw {
            scissor: Area::all(&image),
            blending: Blending::Opaque,
            tables: None,
            root: &root,
            vertices: 6,
        };
        let pass = Pass { image, area: Area::new(&image, min, max)?, background, draw: Some(draw) };
        let first = ATOM + work.len() as u8;
        work.extend(recorder.record(frame, &pass)?.work(first));
    }
    let fence_atom = ATOM + work.len() as u8;
    // SAFETY: the jobs only use `recorder`, `frame` and `pixels`, which all stay mapped and untouched
    // until every event below. Any error before then exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    checks::take_events(gpu, ATOM, fence_atom)
}

/// Two white triangles in `triangle.slang`'s format, over the image's left half and past its edges
fn rectangle() -> Vec<u32> {
    let (left, top, right, bottom) = (-1.5f32, -1.5f32, 0.0f32, 1.5f32);
    [[left, top], [right, top], [left, bottom], [left, bottom], [right, top], [right, bottom]]
        .iter()
        .flat_map(|&[x, y]| [x, y, 1.0, 1.0, 1.0, 1.0])
        .map(f32::to_bits)
        .collect()
}

fn replace(expected: &mut [u32], (min, max): Corners, background: [u8; 4], drawn: [u8; 4]) {
    for y in min[1]..=max[1] {
        for x in min[0]..=max[0] {
            let colour = if x < WIDTH / 2 { drawn } else { background };
            expected[(y * STRIDE / 4 + x) as usize] = u32::from_le_bytes(colour);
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
