//! Draws whole canvases as glassdeck-gpu does with Murrine: from their packages, with their GPU
//! code and scripts, into display-like buffers. It compares every frame with what GL drew on the PC, but
//! only the last one decides whether a canvas passes. Each is also drawn turned, and the last frame must
//! be exactly the same picture turned round. Each is drawn compressed too, as on the display, which
//! only shows whether every block was written: nothing here can read a compressed picture back.
//! `run_before` compares each with an older package's pictures.
//! `native/glassdeck-shaderc/canvases.sh --test-data` makes the files.

use std::fs;
use std::io::ErrorKind;
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use drm_fourcc::{DrmFourcc, DrmModifier};
use glassdeck_gpu::murrine_canvas::MurrineCanvas;
use murrine::framebuffer::{AFBC_MODIFIER, AfbcLayout};
use glassdeck_draw::{input_words, render_size};
use glassdeck_gpu::state::CanvasState;
use glassdeck_package::{CanvasFiles, MurrineCode, Board};
use glassdeck_proto::compositor::BufferLayout;
use serde::Deserialize;

use crate::arm::PICTURES;
use crate::bench::boards;
use crate::compare::{Differences, OddOneOut, TOLERANCE};
use crate::imported::Buffer;

pub const FOLDER: &str = "/usr/lib/murrine-test/canvases";
const DESCRIPTION: &str = ".canvas.json";
/// Folders of older packages, and how far each pixel can be from theirs. A compiler change that only
/// schedules differently mustn't change any, but one that changes the maths can round differently.
const BEFORE: [(&str, u8); 2] = [("before-same", 0), ("before-close", 1)];
/// Drawn into in turn, as on the display
const BUFFERS: usize = 2;
const PIXEL_BYTES: u32 = 4;
const UNTOUCHED: u32 = 0xa5a5_a5a5;
/// A compressed block's side, and its header's size in words
const BLOCK: u32 = 16;
const HEADER_WORDS: usize = 4;
/// After the picture in each buffer, to check that nothing else is written
const SPARE_BYTES: u32 = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub screen: [u32; 2],
    pub frames: Vec<Inputs>,
}

impl Canvas {
    pub fn read(folder: &Path, name: &str) -> Result<Self> {
        let path = folder.join(format!("{name}{DESCRIPTION}"));
        let json = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_slice(&json).with_context(|| format!("reading {}", path.display()))
    }
}

/// Floats are as their bits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub time: u32,
    pub delta: u32,
    pub index: u32,
    pub inputs: Vec<u32>,
}

/// A canvas's package, with a script that writes the same inputs the PC used.
pub struct Replay {
    pub package: Board,
    pub files: CanvasFiles,
    pub frames: Canvas,
}

impl Replay {
    pub fn read(folder: &Path, name: &str) -> Result<Self> {
        let package = Board::open(&folder.join(format!("{name}.board")))?;
        let path = folder.join(format!("{name}.replay.luau"));
        let script = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let files = CanvasFiles { script: Some(script), messages: None, ..CanvasFiles::read(&package)? };
        let frames = Canvas::read(folder, name)?;
        let size = render_size(files.canvas.scale);
        ensure!(size == frames.screen.into(), "the package draws at {size:?}, not {:?}", frames.screen);
        Ok(Self { package, files, frames })
    }
}

pub fn run(heap: &OwnedFd) -> Result<()> {
    let folder = Path::new(FOLDER);
    if !folder.is_dir() {
        println!("milestone 5, canvases: SKIPPED, as there's no {FOLDER}");
        return Ok(());
    }
    let mut failed = Vec::new();
    for name in names(folder)? {
        let replay = Replay::read(folder, &name)?;
        let pictures = draw(heap, &replay, false).with_context(|| format!("drawing {name}"))?;
        let turned = draw(heap, &replay, true).with_context(|| format!("drawing {name} turned"))?;
        let upright = turned.last().map(|picture| picture.as_chunks::<3>().0.iter().rev().flatten().copied().collect());
        let same_turned = pictures.last() == upright.as_ref();
        println!("milestone 5, {name} is the same picture turned: {}", verdict(same_turned));

        let pc = folder.join(format!("{name}.rgb"));
        let pc = fs::read(&pc).with_context(|| format!("reading {}", pc.display()))?;
        let close = compare(&name, replay.frames.screen[0], &pictures, &pc)?;
        println!("milestone 5, {name} within {TOLERANCE} of GL: {}", verdict(close));
        let compressed = draw_compressed(heap, &replay).with_context(|| format!("drawing {name} compressed"))?;
        println!("{name} drawn compressed, every block written and nothing after: {}", verdict(compressed));
        if !(close && same_turned && compressed) {
            failed.push(name);
        }
    }
    ensure!(failed.is_empty(), "not as expected: {}", failed.join(", "));
    Ok(())
}

pub fn run_before(heap: &OwnedFd) -> Result<()> {
    let folder = Path::new(FOLDER);
    let olders: Vec<_> = BEFORE.into_iter().filter(|(older, _)| folder.join(older).is_dir()).collect();
    ensure!(!olders.is_empty(), "there are no older packages to compare with in {}", folder.display());
    let mut failed = Vec::new();
    for (older, limit) in olders {
        for board in boards(&folder.join(older))? {
            let name = board.file_stem().context("a canvas has no name")?.to_string_lossy().into_owned();
            let after = Replay::read(folder, &name)?;
            let before = Replay { package: Board::open(&board)?, ..Replay::read(folder, &name)? };
            let code = |replay: &Replay| MurrineCode::read(&replay.package, &replay.files.canvas);
            ensure!(code(&before)? != code(&after)?, "{name}'s code is the same as in {older}, so this wouldn't compare anything");
            for turned in [false, true] {
                let pictures = [&before, &after].map(|replay| draw(heap, replay, turned));
                let [before, after] = pictures;
                let (before, after) = (before.with_context(|| format!("drawing {name} from {older}"))?, after.with_context(|| format!("drawing {name}"))?);
                ensure!(before.len() == after.len(), "{name} has {} frames, not {}", after.len(), before.len());
                let mut passed = true;
                for (n, (before, after)) in before.iter().zip(&after).enumerate() {
                    let found = Differences::between(before, after)?;
                    println!("{name} frame {n}, turned {turned}, and {older}'s: {found}, allowed {limit}");
                    passed &= found.largest <= limit;
                }
                println!("{name}, turned {turned}, within {limit} of {older}'s: {}", verdict(passed));
                if !passed {
                    failed.push(format!("{name}, turned {turned}"));
                }
            }
        }
    }
    ensure!(failed.is_empty(), "not as expected: {}", failed.join("; "));
    Ok(())
}

pub fn verdict(passed: bool) -> &'static str {
    if passed { "PASS" } else { "FAIL" }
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

/// Every frame's picture, in order, as RGB.
fn draw(heap: &OwnedFd, replay: &Replay, turned: bool) -> Result<Vec<Vec<u8>>> {
    let Replay { package, files, frames } = replay;
    let [width, height] = frames.screen;
    let stride = width * PIXEL_BYTES;
    let layout = BufferLayout {
        width,
        height,
        fourcc: DrmFourcc::Xrgb8888 as u32,
        stride,
        offset: 0,
        modifier: DrmModifier::Linear.into(),
    };
    let bytes = stride * height;
    let len = (bytes + SPARE_BYTES).next_multiple_of(SPARE_BYTES) as usize;
    let mut buffers = (0..BUFFERS).map(|_| Buffer::new(heap, len)).collect::<Result<Vec<_>>>()?;
    for buffer in &mut buffers {
        buffer.with_words(|words| words.fill(UNTOUCHED))?;
    }
    let code = MurrineCode::read(package, &files.canvas)?;
    let shared: Vec<_> = buffers.iter().map(|buffer| (buffer.fd.as_fd(), layout)).collect();
    let mut canvas = MurrineCanvas::open(&files.canvas, files.script.is_some(), &code, &shared, turned)?;

    let mut state = CanvasState::new(files, std::rc::Rc::new(|text| println!("keyboard.luau: {text}")), glassdeck_layout::Variant::Ansi)?;
    let mut pictures = Vec::new();
    for (n, frame) in frames.frames.iter().enumerate() {
        let step = state.step(f32::from_bits(frame.time))?.with_context(|| format!("frame {n} wasn't drawn"))?;
        let clock = (step.clock.seconds.to_bits(), step.clock.delta.to_bits(), step.clock.index);
        ensure!(clock == (frame.time, frame.delta, frame.index), "frame {n}'s clock isn't the same: {:?}", step.clock);
        ensure!(input_words(&files.canvas, state.inputs())? == frame.inputs, "frame {n}'s inputs aren't the same bits");
        let index = n % BUFFERS;
        canvas = canvas.draw(index, step.clock, state.inputs())?;
        let (picture, spare) = buffers[index].with_words(|words| {
            let (picture, spare) = words.split_at((bytes / PIXEL_BYTES) as usize);
            let rgb = picture.iter().flat_map(|pixel| {
                let [b, g, r, _] = pixel.to_le_bytes();
                [r, g, b]
            });
            (rgb.collect::<Vec<u8>>(), spare.iter().all(|word| *word == UNTOUCHED))
        })?;
        ensure!(spare, "frame {n} wrote after its picture");
        pictures.push(picture);
    }
    canvas.check_stack_guards()?;
    Ok(pictures)
}

/// Whether every frame, drawn compressed and turned as on the keyboard, wrote every block's header
/// and nothing after the picture.
fn draw_compressed(heap: &OwnedFd, replay: &Replay) -> Result<bool> {
    let Replay { package, files, frames } = replay;
    let [width, height] = frames.screen;
    let layout = BufferLayout {
        width,
        height,
        fourcc: DrmFourcc::Xrgb8888 as u32,
        stride: width * PIXEL_BYTES,
        offset: 0,
        modifier: AFBC_MODIFIER,
    };
    let size = AfbcLayout::new(width, height)?.size();
    let len = (size + SPARE_BYTES).next_multiple_of(SPARE_BYTES) as usize;
    let mut buffers = (0..BUFFERS).map(|_| Buffer::new(heap, len)).collect::<Result<Vec<_>>>()?;
    for buffer in &mut buffers {
        buffer.with_words(|words| words.fill(UNTOUCHED))?;
    }
    let code = MurrineCode::read(package, &files.canvas)?;
    let shared: Vec<_> = buffers.iter().map(|buffer| (buffer.fd.as_fd(), layout)).collect();
    let mut canvas = MurrineCanvas::open(&files.canvas, files.script.is_some(), &code, &shared, true)?;

    let blocks = (width.div_ceil(BLOCK) * height.div_ceil(BLOCK)) as usize;
    let mut state = CanvasState::new(files, std::rc::Rc::new(|text| println!("keyboard.luau: {text}")), glassdeck_layout::Variant::Ansi)?;
    let mut passed = true;
    for (n, frame) in frames.frames.iter().enumerate() {
        let time = f32::from_bits(frame.time);
        let step = state.step(time)?.with_context(|| format!("frame {n} wasn't drawn"))?;
        let index = n % BUFFERS;
        canvas = canvas.draw(index, step.clock, state.inputs())?;
        let (unwritten, spare) = buffers[index].with_words(|words| {
            let headers = words[..blocks * HEADER_WORDS].chunks(HEADER_WORDS);
            let unwritten = headers.filter(|header| header.iter().all(|&word| word == UNTOUCHED)).count();
            (unwritten, words[(size / 4) as usize..].iter().all(|&word| word == UNTOUCHED))
        })?;
        println!("compressed frame {n}: {unwritten} of {blocks} headers unwritten, nothing after the picture: {spare}");
        passed &= unwritten == 0 && spare;
        buffers[index].with_words(|words| words.fill(UNTOUCHED))?;
    }
    canvas.check_stack_guards()?;
    Ok(passed)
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
