//! Draws ASTC textures: hand-made one-colour blocks, to check where the block size goes and how rows
//! are laid out, and images astcenc encoded, against astcenc's own decode.

use anyhow::{Context, Result, ensure};
use murrine::program::Program;
use murrine::texture::{self, Tables, TextureWords};
use murrine::v7::{Channel, Format, PixelFormat, RgbComponentOrder, SurfaceWithStride, Texture, TextureDimension, TextureLayout};
use murrine::{Frame, Kbase};

use crate::painter::Painter;
use crate::textures::{Pixels, Quad, draw, upload};

const ATOM: u8 = 200;
const ASSET_PAGES: usize = 64;
/// Mali's `ASTC 2D Dimension` for a block side
fn side_code(side: u32) -> Result<u64> {
    Ok(match side {
        4 => 0,
        5 => 1,
        6 => 2,
        8 => 4,
        10 => 6,
        12 => 7,
        _ => anyhow::bail!("no ASTC blocks are {side} wide"),
    })
}

struct Astc {
    block: [u32; 2],
    width: u32,
    height: u32,
    blocks: Vec<u8>,
}

impl Astc {
    fn parse(file: &[u8]) -> Result<Self> {
        ensure!(file.len() >= 16 && file[..4] == [0x13, 0xab, 0xa1, 0x5c], "this isn't an .astc file");
        let three = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], 0]);
        Ok(Self { block: [file[4] as u32, file[5] as u32], width: three(7), height: three(10), blocks: file[16..].to_vec() })
    }

    /// Blocks of one colour each, picked by their place, so a wrong stride or block size shows.
    fn solid(block: [u32; 2], width: u32, height: u32) -> (Self, Pixels) {
        let colour = |bx: u32, by: u32| [(bx * 37 + 20) as u8, (by * 53 + 30) as u8, ((bx + by) * 29 + 40) as u8, 255];
        let [across, down] = [width.div_ceil(block[0]), height.div_ceil(block[1])];
        let mut blocks = Vec::new();
        for by in 0..down {
            for bx in 0..across {
                blocks.extend(0xFFFF_FFFF_FFFF_FDFCu64.to_le_bytes());
                for channel in colour(bx, by) {
                    blocks.extend((channel as u16 * 257).to_le_bytes());
                }
            }
        }
        let pixels = Pixels::new(width, height, |x, y| colour(x / block[0], y / block[1]));
        (Self { block, width, height, blocks }, pixels)
    }

    fn texture(&self, assets: &mut Frame) -> Result<TextureWords> {
        let across = self.width.div_ceil(self.block[0]);
        let row = across * 16;
        let stride = row.next_multiple_of(64);
        let mut padded = vec![0u8; (stride * self.height.div_ceil(self.block[1])) as usize];
        for (to, from) in padded.chunks_mut(stride as usize).zip(self.blocks.chunks(row as usize)) {
            to[..from.len()].copy_from_slice(from);
        }
        let words: Vec<u32> = padded.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        let base = assets.push_slice(&words)?.address();
        let tag = side_code(self.block[1])? << 3 | side_code(self.block[0])?;
        ensure!(base & 63 == 0, "blocks at {base:#x} leave no room for the block size");
        let surface = SurfaceWithStride { pointer: base | tag, row_stride: stride as i32, surface_stride: 0 }.pack()?;
        let surface = assets.push(&surface)?;
        let format = PixelFormat { format: Format::Astc2DLdr, order: RgbComponentOrder::Rgba, srgb: false };
        let texture = Texture {
            dimension: TextureDimension::_2D,
            width: self.width,
            height: self.height,
            surfaces: surface.address(),
            ..Texture::new(format, [Channel::R, Channel::G, Channel::B, Channel::A], TextureLayout::Linear)
        };
        Ok(texture.pack()?)
    }
}

fn reference(raw: &[u8]) -> Pixels {
    let [w, h] = [0, 4].map(|at| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap()));
    let rgba = raw[8..].as_chunks::<4>().0.to_vec();
    Pixels { width: w, height: h, rgba }
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/textured.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/textured.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/textured.frag.bin"),
    )?;
    let encoded = [
        (&include_bytes!("../testdata/astc/orb96-4x4.astc")[..], &include_bytes!("../testdata/astc/orb96-4x4.rgba")[..]),
        (include_bytes!("../testdata/astc/soft96-4x4.astc"), include_bytes!("../testdata/astc/soft96-4x4.rgba")),
        (include_bytes!("../testdata/astc/orb96-6x6.astc"), include_bytes!("../testdata/astc/orb96-6x6.rgba")),
        (include_bytes!("../testdata/astc/soft96-6x6.astc"), include_bytes!("../testdata/astc/soft96-6x6.rgba")),
    ];

    let mut assets = Frame::new(gpu, ASSET_PAGES)?;
    let mask = Pixels::new(4, 4, |_, _| [255, 0, 0, 0]);
    let mask_words: Vec<u32> = mask.rgba.iter().copied().map(u32::from_le_bytes).collect();
    let mut textures = vec![upload(&mut assets, [4, 4], &mask_words)?];
    let mut images = vec![mask];

    for (block, width, height) in [([4, 4], 40, 28), ([6, 6], 38, 28)] {
        let (astc, pixels) = Astc::solid(block, width, height);
        textures.push(astc.texture(&mut assets)?);
        images.push(pixels);
    }
    for (file, raw) in encoded {
        let astc = Astc::parse(file)?;
        let pixels = reference(raw);
        ensure!([astc.width, astc.height] == [pixels.width, pixels.height], "an image and its reference differ in size");
        textures.push(astc.texture(&mut assets)?);
        images.push(pixels);
    }

    let tables = Tables {
        textures: assets.push_slice(textures.as_flattened())?,
        texture_count: textures.len() as u32,
        samplers: assets.push_slice(&texture::linear_sampler()?)?,
        sampler_count: 1,
    };
    let mut painter = Painter::new(gpu, program, Some(tables))?;
    let at = |image: u32, x: u32, size: [u32; 2], tolerance: f32| Quad { min: [x, 0], max: [x + size[0], size[1]], image, tolerance };

    let solid = [at(1, 0, [40, 28], 1.0), at(2, 50, [38, 28], 1.0)];
    draw(&mut painter, &images, &solid, ATOM).context("drawing one-colour ASTC blocks")?;
    println!("astc: one-colour 4x4 and 6x6 blocks, linear, block size in the address: PASS");

    for (first, name, step) in [(3, "4x4", 3), (5, "6x6", 6)] {
        let quads = [at(first, 0, [96, 96], 1.0), at(first + 1, 100, [96, 96], 1.0)];
        draw(&mut painter, &images, &quads, ATOM + step).with_context(|| format!("drawing astcenc's {name} images"))?;
        println!("astc: astcenc's {name} GIF crop and soft-alpha disc match its own decode: PASS");
    }
    Ok(())
}
