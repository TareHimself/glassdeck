//! Draws whole canvases as GL does, and compares each one's last frame with what GL drew on the PC.
//! `native/glassdeck-shaderc/canvases.sh --test-data` makes the files.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, Image, ImageFormat};
use glassdeck_mali::pass::{Draw, Pass, Recorder};
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;
use glassdeck_mali::texture::{self, Tables};
use glassdeck_mali::{Frame, Kbase, Memory};
use serde::Deserialize;

use crate::checks;

const FOLDER: &str = "/usr/lib/glassdeck-mali-test/canvases";
const DESCRIPTION: &str = ".canvas.json";
const ATOM: u8 = 1;
const PANEL: [f32; 2] = [1920.0, 1080.0];
const FRAME_PAGES: usize = 16;
const TOLERANCE: u8 = 4;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Canvas {
    screen: [u32; 2],
    targets: Vec<Target>,
    /// Which target each pass draws into
    passes: Vec<usize>,
    frames: Vec<Inputs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    size: [u32; 2],
    format: Format,
    feedback: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Format {
    Rgba8,
    Rgba16f,
}

/// Floats are as their bits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    time: u32,
    delta: u32,
    index: u32,
    inputs: Vec<u32>,
}

struct Picture<'a> {
    memory: Memory<'a>,
    image: Image,
    stride: u32,
}

impl<'a> Picture<'a> {
    /// Starts as zeros, as GL clears its targets.
    fn new(gpu: &'a Kbase, format: Format, [width, height]: [u32; 2]) -> Result<Self> {
        let (format, pixel) = match format {
            Format::Rgba8 => (ImageFormat::Rgba8, 4),
            Format::Rgba16f => (ImageFormat::Rgba16F, 8),
        };
        let stride = (width * pixel).next_multiple_of(64);
        let bytes = (stride * height) as usize;
        let mut memory = gpu.alloc(bytes.div_ceil(4096))?;
        memory.write_u32s(0, &vec![0; bytes / 4]);
        let image = Image::new(format, memory.gpu_address(0), width, height, stride)?;
        Ok(Self { memory, image, stride })
    }
}

/// A target's picture, or with feedback the two it swaps between.
struct Surface<'a> {
    pictures: Vec<Picture<'a>>,
    shown: usize,
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let folder = Path::new(FOLDER);
    if !folder.is_dir() {
        println!("milestone 5, canvases: SKIPPED, as there's no {FOLDER}");
        return Ok(());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let file = entry?.file_name().to_string_lossy().into_owned();
        names.extend(file.strip_suffix(DESCRIPTION).map(str::to_owned));
    }
    names.sort();
    ensure!(!names.is_empty(), "there are no canvases in {FOLDER}");

    let mut failed = Vec::new();
    for name in names {
        let same = draw(gpu, folder, &name).with_context(|| format!("drawing {name}"))?;
        println!("milestone 5, {name} within {TOLERANCE} of GL: {}", if same { "PASS" } else { "FAIL" });
        if !same {
            failed.push(name);
        }
    }
    ensure!(failed.is_empty(), "different from GL: {}", failed.join(", "));
    Ok(())
}

fn draw(gpu: &Kbase, folder: &Path, name: &str) -> Result<bool> {
    let read = |suffix: &str| {
        let path = folder.join(format!("{name}{suffix}"));
        fs::read(&path).with_context(|| format!("reading {}", path.display()))
    };
    let canvas: Canvas = serde_json::from_slice(&read(DESCRIPTION)?)?;
    let stages = (0..=canvas.passes.len())
        .map(|stage| {
            let json = String::from_utf8(read(&format!(".{stage}.json"))?)?;
            let vertex = read(&format!(".{stage}.vert.bin"))?;
            let fragment = read(&format!(".{stage}.frag.bin"))?;
            Recorder::new(gpu, Program::parse(&json, &vertex, &fragment)?)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut surfaces = canvas
        .targets
        .iter()
        .map(|target| {
            let count = if target.feedback { 2 } else { 1 };
            let pictures = (0..count).map(|_| Picture::new(gpu, target.format, target.size));
            Ok(Surface { pictures: pictures.collect::<Result<_>>()?, shown: 0 })
        })
        .collect::<Result<Vec<_>>>()?;
    let screen = Picture::new(gpu, Format::Rgba8, canvas.screen)?;
    let mut frame = Frame::new(gpu, FRAME_PAGES)?;

    let (show, passes) = stages.split_last().context("a canvas has at least one function")?;
    for inputs in &canvas.frames {
        for (recorder, &target) in passes.iter().zip(&canvas.passes) {
            let surface = &surfaces[target];
            let drawing = (surface.shown + 1) % surface.pictures.len();
            stage(gpu, recorder, &mut frame, inputs, &surfaces, &surface.pictures[drawing].image)?;
            surfaces[target].shown = drawing;
        }
        stage(gpu, show, &mut frame, inputs, &surfaces, &screen.image)?;
    }
    for (stage, recorder) in stages.iter().enumerate() {
        recorder.check_stack_guards().with_context(|| format!("stage {stage}"))?;
    }
    println!("canvas {name}: {} frames of {} stages drawn, nothing wrote beside a stack", canvas.frames.len(), stages.len());
    compare(name, &screen, &read(".rgb")?)
}

fn stage(
    gpu: &Kbase,
    recorder: &Recorder,
    frame: &mut Frame,
    inputs: &Inputs,
    surfaces: &[Surface],
    target: &Image,
) -> Result<()> {
    // SAFETY: each stage waits for its jobs, so none is running.
    unsafe { frame.reset() };
    let mut textures = Vec::new();
    for surface in surfaces {
        let image = &surface.pictures[surface.shown].image;
        let pixels = frame.push(&texture::surface(image)?)?;
        textures.extend(texture::texture(image, pixels)?);
    }
    let tables = match surfaces.len() {
        0 => None,
        count => Some(Tables {
            textures: frame.push_slice(&textures)?,
            texture_count: count as u32,
            samplers: frame.push_slice(&texture::linear_sampler()?)?,
            sampler_count: 1,
        }),
    };
    let words = frame.push_slice(&inputs.inputs)?.address();
    let [width, height] = [target.width(), target.height()].map(|side| (side as f32).to_bits());
    let [panel_width, panel_height] = PANEL.map(f32::to_bits);
    let Inputs { time, delta, index, .. } = *inputs;
    let padding = 0;
    let root = [
        words as u32, (words >> 32) as u32, time, delta, index, width, height, panel_width, panel_height, padding,
    ];
    let all = Area::all(target);
    let draws = [Draw {
        viewport: all,
        scissor: all,
        blending: Blending::Opaque,
        tables,
        root: &root,
        vertices: 3,
    }];
    let pass = Pass { image: *target, area: all, background: [0; 4], draws: &draws };
    let work = recorder.record(frame, &pass)?.work(ATOM);
    let fence_atom = ATOM + work.len() as u8;
    // SAFETY: what the jobs use stays mapped and untouched until the events below. Any error before
    // then exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    checks::take_events(gpu, ATOM, fence_atom)
}

/// Whether every pixel is close enough to GL's.
fn compare(name: &str, drawn: &Picture, expected: &[u8]) -> Result<bool> {
    const LIMITS: [u8; 4] = [1, 2, TOLERANCE, 16];
    let (width, height) = (drawn.image.width(), drawn.image.height());
    let count = (width * height) as usize;
    ensure!(expected.len() == count * 3, "GL's picture is {} bytes", expected.len());
    let (mut over, mut worst, mut total) = ([0u32; LIMITS.len()], (0, String::new()), 0u64);
    for (i, want) in (0..).zip(expected.chunks(3)) {
        let (x, y) = (i % width, i / width);
        let got = drawn.memory.read_u32((y * drawn.stride + x * 4) as usize).to_le_bytes();
        let furthest = got.iter().zip(want).map(|(got, want)| got.abs_diff(*want)).max().unwrap_or(0);
        total += u64::from(furthest);
        for (over, limit) in over.iter_mut().zip(LIMITS) {
            *over += u32::from(furthest > limit);
        }
        if furthest > worst.0 {
            worst = (furthest, format!(" at ({x}, {y}): {got:?}, GL {want:?}"));
        }
    }
    let average = total as f64 / count as f64;
    println!("canvas {name}: of {count} pixels, out by more than {LIMITS:?}: {over:?}; average {average:.3}, largest {}{}", worst.0, worst.1);
    Ok(worst.0 <= TOLERANCE)
}
