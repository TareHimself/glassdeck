//! Draws whole canvases as GL does, and compares every frame with what GL drew on the PC. Only the last
//! one decides whether a canvas passes.
//! `native/glassdeck-shaderc/canvases.sh --test-data` makes the files.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, Image, ImageFormat};
use glassdeck_mali::pass::{Draw, Pass, Recorder};
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;
use glassdeck_mali::texture::{self, Tables};
use glassdeck_mali::{Frame, Kbase, Memory};
use serde::Deserialize;

use crate::arm::PICTURES;
use crate::checks;
use crate::compare::{Differences, OddOneOut, TOLERANCE};

pub const FOLDER: &str = "/usr/lib/glassdeck-mali-test/canvases";
const DESCRIPTION: &str = ".canvas.json";
const ATOM: u8 = 1;
const PANEL: [f32; 2] = [1920.0, 1080.0];
const FRAME_PAGES: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub screen: [u32; 2],
    targets: Vec<Target>,
    /// Which target each pass draws into
    passes: Vec<usize>,
    pub frames: Vec<Inputs>,
}

impl Canvas {
    pub fn read(folder: &Path, name: &str) -> Result<Self> {
        let path = folder.join(format!("{name}{DESCRIPTION}"));
        let json = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_slice(&json).with_context(|| format!("reading {}", path.display()))
    }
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
pub struct Inputs {
    pub time: u32,
    delta: u32,
    pub index: u32,
    pub inputs: Vec<u32>,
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

    /// For an RGBA8 picture.
    fn rgb(&self) -> Vec<u8> {
        let pixel = |x, y| self.memory.read_u32((y * self.stride + x * 4) as usize).to_le_bytes();
        let places = (0..self.image.height()).flat_map(|y| (0..self.image.width()).map(move |x| (x, y)));
        places.map(|(x, y)| pixel(x, y)).flat_map(|[r, g, b, _]| [r, g, b]).collect()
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
    let mut failed = Vec::new();
    for name in names(folder)? {
        let same = draw(gpu, folder, &name).with_context(|| format!("drawing {name}"))?;
        println!("milestone 5, {name} within {TOLERANCE} of GL: {}", if same { "PASS" } else { "FAIL" });
        if !same {
            failed.push(name);
        }
    }
    ensure!(failed.is_empty(), "different from GL: {}", failed.join(", "));
    Ok(())
}

pub fn names(folder: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).with_context(|| format!("listing {}", folder.display()))? {
        let file = entry?.file_name().to_string_lossy().into_owned();
        names.extend(file.strip_suffix(DESCRIPTION).map(str::to_owned));
    }
    ensure!(!names.is_empty(), "there are no canvases in {}", folder.display());
    names.sort();
    Ok(names)
}

fn draw(gpu: &Kbase, folder: &Path, name: &str) -> Result<bool> {
    let read = |suffix: &str| {
        let path = folder.join(format!("{name}{suffix}"));
        fs::read(&path).with_context(|| format!("reading {}", path.display()))
    };
    let canvas = Canvas::read(folder, name)?;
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

    let mut pictures = Vec::new();
    let (show, passes) = stages.split_last().context("a canvas has at least one function")?;
    for inputs in &canvas.frames {
        for (recorder, &target) in passes.iter().zip(&canvas.passes) {
            let surface = &surfaces[target];
            let drawing = (surface.shown + 1) % surface.pictures.len();
            stage(gpu, recorder, &mut frame, inputs, &surfaces, &surface.pictures[drawing].image)?;
            surfaces[target].shown = drawing;
        }
        stage(gpu, show, &mut frame, inputs, &surfaces, &screen.image)?;
        pictures.push(screen.rgb());
    }
    for (stage, recorder) in stages.iter().enumerate() {
        recorder.check_stack_guards().with_context(|| format!("stage {stage}"))?;
    }
    println!("canvas {name}: {} frames of {} stages drawn, nothing wrote beside a stack", canvas.frames.len(), stages.len());
    compare(name, screen.image.width(), &pictures, &read(".rgb")?)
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

/// Whether every pixel of the last frame is close enough to the PC's. The other frames, and ARM's
/// pictures, only help explain the differences.
fn compare(name: &str, width: u32, ours: &[Vec<u8>], pc: &[u8]) -> Result<bool> {
    let last = ours.last().context("there are no frames")?;
    let split = |pictures: &[u8]| -> Result<Vec<Vec<u8>>> {
        let expected = last.len() * ours.len();
        ensure!(pictures.len() == expected, "{} bytes isn't {} frames", pictures.len(), ours.len());
        Ok(pictures.chunks(last.len()).map(<[u8]>::to_vec).collect())
    };
    let pc = split(pc)?;
    let path = Path::new(PICTURES).join(format!("{name}.rgb"));
    let arm = match fs::read(&path) {
        Ok(arm) => Some(split(&arm).with_context(|| format!("reading {}", path.display()))?),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            println!("canvas {name}: ARM's driver didn't draw it");
            None
        }
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };

    let mut passed = false;
    for (index, (ours, pc)) in ours.iter().zip(&pc).enumerate() {
        let from_pc = Differences::between(ours, pc)?;
        let at = from_pc.at(width);
        println!("canvas {name} frame {index}, ours and the PC's: {from_pc}, at {at:?}");
        if let Some(arm) = arm.as_ref().map(|arm| &arm[index]) {
            let from_arm = Differences::between(ours, arm)?;
            println!("canvas {name} frame {index}, ours and ARM's: {from_arm}, at {:?}", from_arm.at(width));
            let between = Differences::between(arm, pc)?;
            println!("canvas {name} frame {index}, ARM's and the PC's: {between}, at {:?}", between.at(width));
            println!("canvas {name} frame {index}, {}", OddOneOut::among(ours, arm, pc)?);
        }
        passed = from_pc.largest <= TOLERANCE;
    }
    Ok(passed)
}
