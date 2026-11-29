//! Draws glassdeck-gpu's widget scenes with the widget shader, and compares them with the GL painter's
//! pictures of them.

use std::fmt;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, Image, ImageFormat};
use glassdeck_mali::pass::{Draw, Pass, Recorder};
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;
use glassdeck_mali::texture::{self, Tables};
use glassdeck_mali::{Frame, Kbase, Memory};

use crate::checks::{self, UNTOUCHED};
use crate::scenes::{self, SCENES, SHAPE_WORDS, Scene, SceneFile};
use crate::textures;

const FIRST_ATOM: u8 = 180;
const FRAME_PAGES: usize = 64;
const ASSET_PAGES: usize = 64;
const TRANSPARENT: [u8; 4] = [0; 4];

/// An image to draw into, with a gap after each row and a row after the last, to catch stray writes
pub struct Target<'a> {
    memory: Memory<'a>,
    pub image: Image,
    stride: u32,
}

impl<'a> Target<'a> {
    pub fn new(gpu: &'a Kbase, size: [u32; 2]) -> Result<Self> {
        Self::with_format(gpu, ImageFormat::Rgba8, size)
    }

    pub fn with_format(gpu: &'a Kbase, format: ImageFormat, [width, height]: [u32; 2]) -> Result<Self> {
        let stride = (width * 4).next_multiple_of(64) + 64;
        let bytes = (stride * (height + 1)) as usize;
        let mut memory = gpu.alloc(bytes.div_ceil(4096))?;
        memory.write_u32s(0, &vec![UNTOUCHED; bytes / 4]);
        let image = Image::new(format, memory.gpu_address(0), width, height, stride)?;
        Ok(Self { memory, image, stride })
    }

    pub fn write(&mut self, x: u32, y: u32, pixel: u32) {
        self.memory.write_u32s((y * self.stride + x * 4) as usize, &[pixel]);
    }

    /// Whether every word after a row or the last row is `word`
    pub fn around_is(&self, word: u32) -> bool {
        let (width, height) = (self.image.width(), self.image.height());
        let around = |x, y| x >= width || y >= height;
        (0..=height).flat_map(|y| (0..self.stride / 4).map(move |x| (x, y))).filter(|&(x, y)| around(x, y)).all(|(x, y)| {
            self.memory.read_u32((y * self.stride + x * 4) as usize) == word
        })
    }

    /// Without what's around them
    pub fn pixels(&self) -> Vec<u32> {
        let (width, height) = (self.image.width(), self.image.height());
        let pixel = |x, y| self.memory.read_u32((y * self.stride + x * 4) as usize);
        (0..height).flat_map(|y| (0..width).map(move |x| pixel(x, y))).collect()
    }
}

/// How a picture differs from its reference, by each pixel's furthest channel
pub struct Differences {
    tolerance: u8,
    largest: u8,
    over_one: u32,
    over_tolerance: u32,
    /// Changed words round the picture
    outside: u32,
}

impl Differences {
    pub fn passed(&self) -> bool {
        self.over_tolerance == 0 && self.outside == 0
    }
}

impl fmt::Display for Differences {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { tolerance, largest, over_one, over_tolerance, outside } = self;
        write!(
            f,
            "largest difference {largest} (allowed {tolerance}), {over_one} pixels out by more than 1, \
             {over_tolerance} by too much, {outside} changed outside"
        )
    }
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/widgets.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/widgets.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/widgets.frag.bin"),
    )?;
    let recorder = Recorder::new(gpu, program)?;
    let mut atom = FIRST_ATOM;
    let mut failed = Vec::new();
    for file in &SCENES {
        let scene = Scene::parse(file.json, file.bin).with_context(|| file.name)?;
        let found =
            draw(gpu, &recorder, &scene, file, atom).with_context(|| format!("drawing {}", file.name))?;
        atom += scene.passes.len() as u8 * 2 + 1;

        let passed = found.passed();
        println!("widgets, {}: {found}: {}", file.name, if passed { "PASS" } else { "FAIL" });
        if !passed {
            failed.push(file.name);
        }
    }
    ensure!(failed.is_empty(), "these scenes are wrong: {}", failed.join(", "));
    println!("milestone 4, the widget shader: PASS");
    Ok(())
}

/// Draws all of a scene's passes as linked jobs, from `atom` on, with a fence after the last.
fn draw(
    gpu: &Kbase,
    recorder: &Recorder,
    scene: &Scene,
    file: &SceneFile,
    atom: u8,
) -> Result<Differences> {
    let mut shapes = gpu.alloc(scene.buffer_bytes().div_ceil(4096))?;
    let base = shapes.gpu_address(0);
    shapes.write_u32s(0, &scene.buffer_at(base));

    let mut assets = Frame::new(gpu, ASSET_PAGES)?;
    let mut textures = Vec::new();
    let mut layers = Vec::new();
    for image in &scene.images {
        let (words, layer) = match image {
            scenes::Image::Uploaded { size, pixels } => {
                (textures::upload(&mut assets, *size, pixels)?, None)
            }
            scenes::Image::Layer => {
                let layer = Target::new(gpu, scene.area)?;
                let surface = assets.push(&texture::surface(&layer.image)?)?;
                (texture::texture(&layer.image, surface)?, Some(layer))
            }
        };
        textures.extend(words);
        layers.push(layer);
    }
    let tables = Tables {
        textures: assets.push_slice(&textures)?,
        texture_count: scene.images.len() as u32,
        samplers: assets.push_slice(&texture::linear_sampler()?)?,
        sampler_count: 1,
    };

    let picture = Target::new(gpu, scene.area)?;
    let mut frame = Frame::new(gpu, FRAME_PAGES)?;
    let mut work = Vec::new();
    for (pass, first) in scene.passes.iter().zip((atom..).step_by(2)) {
        let target = match pass.target {
            Some(index) => layers[index].as_ref().context("a pass's target isn't a layer")?,
            None => &picture,
        };
        let [x, y, width, height] = pass.scissor;
        let first_shape = base + (pass.first_shape * SHAPE_WORDS * 4) as u64;
        let [area_x, area_y] = scene.area.map(|side| (side as f32).to_bits());
        let root = [
            first_shape as u32,
            (first_shape >> 32) as u32,
            area_x,
            area_y,
            pass.turned.into(),
            0,
        ];
        let recorded = recorder.record(
            &mut frame,
            &Pass {
                image: target.image,
                area: Area::all(&target.image),
                background: TRANSPARENT,
                draws: &[Draw {
                    viewport: Area::all(&target.image),
                    scissor: Area::new(&target.image, [x, y], [x + width - 1, y + height - 1])?,
                    blending: Blending::Premultiplied,
                    tables: Some(tables),
                    root: &root,
                    vertices: pass.shapes as u32 * 6,
                }],
            },
        )?;
        work.extend(recorded.work(first));
    }

    let fence_atom = atom + work.len() as u8;
    let started = Instant::now();
    // SAFETY: the jobs only use `recorder`, `shapes`, `assets`, `layers`, `picture` and `frame`, which
    // all stay mapped and untouched until every event below. `Scene::parse` checked what the shader
    // reads. Any error before then exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    println!("{}: {} passes, fence after {:?}", file.name, scene.passes.len(), started.elapsed());
    let found = compare(&picture, scene.area, &scene.reference, file.tolerance);

    checks::take_events(gpu, atom, fence_atom)?;
    Ok(found)
}

pub fn compare(
    picture: &Target,
    [width, height]: [u32; 2],
    reference: &[u32],
    tolerance: u8,
) -> Differences {
    let mut found =
        Differences { tolerance, largest: 0, over_one: 0, over_tolerance: 0, outside: 0 };
    let mut printed = 0;
    for y in 0..=height {
        for x in 0..picture.stride / 4 {
            let got = picture.memory.read_u32((y * picture.stride + x * 4) as usize);
            if x >= width || y >= height {
                found.outside += u32::from(got != UNTOUCHED);
                continue;
            }
            let want = reference[(y * width + x) as usize];
            let channels = got.to_le_bytes().into_iter().zip(want.to_le_bytes());
            let difference = channels.map(|(got, want)| got.abs_diff(want)).max().unwrap_or(0);
            found.largest = found.largest.max(difference);
            found.over_one += u32::from(difference > 1);
            if difference > tolerance {
                found.over_tolerance += 1;
                if printed < 8 {
                    println!("({x}, {y}): {got:#010x}, expected {want:#010x}");
                    printed += 1;
                }
            }
        }
    }
    found
}
