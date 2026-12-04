//! Draws quads that each pick their own texture from one table, and checks every pixel.

use anyhow::{Context, Result};
use murrine::framebuffer::Image;
use murrine::program::Program;
use murrine::texture::{self, Tables};
use murrine::{Frame, Kbase};

use crate::checks::{HEIGHT, WIDTH};
use crate::painter::{Expected, Painter, Scene};

const ATOM: u8 = 160;
const ASSET_PAGES: usize = 8;
pub(crate) const MASK: u32 = 0;
const PATTERN: u32 = 1;
const SMALL: u32 = 2;
/// The first of three images of one colour each
const SOLID: u32 = 3;
/// Squares this many pixels wide: odd, so they don't line up with the GPU's 2x2 pixel quads.
const SQUARE: u32 = 5;

pub(crate) struct Pixels {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<[u8; 4]>,
}

impl Pixels {
    pub(crate) fn new(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Self {
        let rgba = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        Self { width, height, rgba: rgba.map(|(x, y)| pixel(x, y)).collect() }
    }

    /// The colour at `at`, in pixels, blending the four nearest and repeating the edges.
    fn sample(&self, at: [f32; 2]) -> [f32; 4] {
        let [x, y] = at.map(|side| side - 0.5);
        let pixel = |x: f32, y: f32| {
            let x = x.clamp(0.0, (self.width - 1) as f32) as usize;
            let y = y.clamp(0.0, (self.height - 1) as f32) as usize;
            self.rgba[y * self.width as usize + x].map(f32::from)
        };
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = (x - left, y - top);
        let mix = |a: [f32; 4], b: [f32; 4], t: f32| -> [f32; 4] {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
        };
        let above = mix(pixel(left, top), pixel(left + 1.0, top), across);
        let below = mix(pixel(left, top + 1.0), pixel(left + 1.0, top + 1.0), across);
        mix(above, below, down)
    }
}

/// A `Quad` in `textured.slang`, showing all of its image
pub(crate) struct Quad {
    pub(crate) min: [u32; 2],
    pub(crate) max: [u32; 2],
    pub(crate) image: u32,
    pub(crate) tolerance: f32,
}

impl Quad {
    fn words(&self) -> [u32; 10] {
        let [left, top] = self.min.map(|side| (side as f32).to_bits());
        let [right, bottom] = self.max.map(|side| (side as f32).to_bits());
        let one = 1.0f32.to_bits();
        let sampler = 0;
        [left, top, right, bottom, 0, 0, one, one, self.image, sampler]
    }

    fn covers(&self, point: [f32; 2]) -> bool {
        (0..2).all(|i| (self.min[i] as f32..self.max[i] as f32).contains(&point[i]))
    }

    /// Where `point` is across the quad, from 0 to 1
    fn across(&self, point: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            (point[i] - self.min[i] as f32) / (self.max[i] - self.min[i]) as f32
        })
    }
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/textured.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/textured.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/textured.frag.bin"),
    )?;
    let solids = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    let mut images = vec![
        Pixels::new(4, 4, |_, _| [204, 0, 0, 0]),
        Pixels::new(40, 30, |x, y| [x as u8 * 6, y as u8 * 8, (x * 7 + y * 13) as u8, 255]),
        Pixels::new(4, 4, |x, y| [x as u8 * 80, y as u8 * 80, ((x + y) % 2) as u8 * 200, 255]),
    ];
    images.extend(solids.map(|solid| Pixels::new(2, 2, |_, _| solid)));

    // Kept apart from the painter's own frame, which is reset for each draw.
    let mut assets = Frame::new(gpu, ASSET_PAGES)?;
    let mut textures = Vec::new();
    for pixels in &images {
        let words: Vec<u32> = pixels.rgba.iter().copied().map(u32::from_le_bytes).collect();
        textures.extend(upload(&mut assets, [pixels.width, pixels.height], &words)?);
    }
    let tables = Tables {
        textures: assets.push_slice(&textures)?,
        texture_count: images.len() as u32,
        samplers: assets.push_slice(&texture::linear_sampler()?)?,
        sampler_count: 1,
    };
    let mut painter = Painter::new(gpu, program, Some(tables))?;

    let pattern =
        Quad { min: [10, 10], max: [50, 40], image: PATTERN, tolerance: 1.0 };
    draw(&mut painter, &images, &[pattern], ATOM).context("drawing an image at its own size")?;
    println!("milestone 4, a texture at its own size: PASS");

    let small = Quad { min: [60, 10], max: [160, 110], image: SMALL, tolerance: 3.0 };
    draw(&mut painter, &images, &[small], ATOM + 3).context("drawing an image scaled up")?;
    println!("milestone 4, a texture scaled up: PASS");

    let squares: Vec<Quad> = (0..HEIGHT / SQUARE)
        .flat_map(|row| (0..WIDTH / SQUARE).map(move |column| [column, row]))
        .map(|[column, row]| Quad {
            min: [column, row].map(|side| side * SQUARE),
            max: [column, row].map(|side| (side + 1) * SQUARE),
            image: SOLID + (column + row) % 3,
            tolerance: 1.0,
        })
        .collect();
    draw(&mut painter, &images, &squares, ATOM + 6)
        .context("drawing neighbouring quads with different textures")?;
    println!("milestone 4, {} quads with different textures: PASS", squares.len());
    Ok(())
}

/// Copies in `pixels`, which have no padding, and makes a texture of them.
pub fn upload(
    assets: &mut Frame,
    [width, height]: [u32; 2],
    pixels: &[u32],
) -> Result<texture::TextureWords> {
    let stride = (width * 4).next_multiple_of(64);
    let mut words = vec![0; (stride / 4 * height) as usize];
    for (row, pixels) in words.chunks_mut(stride as usize / 4).zip(pixels.chunks(width as usize)) {
        row[..pixels.len()].copy_from_slice(pixels);
    }
    let base = assets.push_slice(&words)?.address();
    let image = Image::rgba8(base, width, height, stride)?;
    let surface = assets.push(&texture::surface(&image)?)?;
    texture::texture(&image, surface)
}

pub(crate) fn draw(painter: &mut Painter, images: &[Pixels], quads: &[Quad], atom: u8) -> Result<()> {
    let pixel_to_clip = [WIDTH, HEIGHT].map(|side| (2.0 / side as f32).to_bits());
    let scene = Scene {
        vertices: quads.len() as u32 * 6,
        data: quads.iter().flat_map(Quad::words).collect(),
        root: [pixel_to_clip[0], pixel_to_clip[1], 1.0f32.to_bits(), MASK],
    };
    painter.draw_linked(&scene, atom, |centre| {
        let Some(quad) = quads.iter().find(|quad| quad.covers(centre)) else {
            return Expected::Background;
        };
        let across = quad.across(centre);
        let sample = |image: u32| {
            let image = &images[image as usize];
            image.sample([across[0] * image.width as f32, across[1] * image.height as f32])
        };
        let mask = sample(MASK)[0] / 255.0;
        Expected::Drawn {
            colour: sample(quad.image).map(|channel| channel * mask),
            tolerance: quad.tolerance,
        }
    })
}
