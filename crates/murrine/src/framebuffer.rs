//! v7 framebuffer descriptors, filled in as Mesa's `pan_emit_fbd` does.

use anyhow::{Result, bail, ensure};

use crate::half;
use crate::ptr::GpuPtr;
use crate::tiler;
use crate::v7::{
    self, AfbcRgbRenderTarget, BlockFormat, Channel, ColorBufferInternalFormat, ColorFormat,
    FramebufferParameters, FramebufferPointer, RenderTarget, RgbRenderTarget, RtBuffer, RtClear,
    TieBreakRule, ZInternalFormat,
};

pub const TILE: u32 = 16;
/// A tile-enable map has one bit for each square of this many pixels.
pub const MAP_CELL: u32 = 32;
const ROW_ALIGN: u32 = 64;
/// A compressed block's side, in pixels
const AFBC_BLOCK: u32 = 16;
/// What the header says about one block
const AFBC_HEADER_BYTES: u32 = 16;
/// For a compressed image's address and its body's, on this GPU (Mesa's `pan_afbc_body_align`)
const AFBC_ALIGN: u32 = 128;
/// DRM's name for `AfbcLayout`'s variant: ARM's AFBC with 16x16 blocks, the lossless colour
/// transform (YTR) and a fixed slot for each block (sparse), one of the layouts the video layer takes.
pub const AFBC_MODIFIER: u64 = 0x08 << 56 | 1 | 1 << 4 | 1 << 6;

const RENDER_TARGETS: u32 = 1;
const FRAMEBUFFER_WORDS: usize = v7::Framebuffer::SIZE / 4;
const RENDER_TARGET_WORDS: usize = RenderTarget::SIZE / 4;
/// The framebuffer, then its one render target.
pub type Framebuffer = [u32; FRAMEBUFFER_WORDS + RENDER_TARGET_WORDS];

/// How a pixel is kept in memory. While it's drawn, a pixel is always RGBA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Rgba8,
    /// The display's, which DRM calls ARGB8888
    Bgra8,
    /// Not limited to 0 to 1. This GPU can't blend into it without a blend shader.
    Rgba16F,
}

impl ImageFormat {
    /// What a pixel takes, both in memory and in a tile
    fn bytes(self) -> u32 {
        match self {
            Self::Rgba8 | Self::Bgra8 => 4,
            Self::Rgba16F => 8,
        }
    }

    fn can_compress(self) -> bool {
        match self {
            Self::Rgba8 | Self::Bgra8 => true,
            Self::Rgba16F => false,
        }
    }

    pub(crate) fn can_blend(self) -> bool {
        match self {
            Self::Rgba8 | Self::Bgra8 => true,
            Self::Rgba16F => false,
        }
    }

    fn clear(self, colour: [u8; 4]) -> Result<RtClear> {
        let [color_0, color_1] = match self {
            Self::Rgba8 | Self::Bgra8 => [u32::from_le_bytes(colour); 2],
            Self::Rgba16F => half::encode_pixel(colour.map(|channel| f32::from(channel) / 255.0))?,
        };
        Ok(RtClear { color_0, color_1, color_2: color_0, color_3: color_1 })
    }
}

/// Where a compressed image's parts are, from its address, for 4-byte pixels in `AFBC_MODIFIER`'s
/// variant. The header has a row of blocks for each 16 rows of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AfbcLayout {
    row_blocks: u32,
    body_offset: u32,
    size: u32,
}

impl AfbcLayout {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        const BLOCK_BYTES: u32 = AFBC_BLOCK * AFBC_BLOCK * 4;
        let (row_blocks, rows) = (width.div_ceil(AFBC_BLOCK), height.div_ceil(AFBC_BLOCK));
        let too_big = || anyhow::anyhow!("a {width}x{height} compressed image is too big");
        let blocks = row_blocks.checked_mul(rows).ok_or_else(too_big)?;
        let header = blocks.checked_mul(AFBC_HEADER_BYTES).ok_or_else(too_big)?;
        let body_offset = header.checked_next_multiple_of(AFBC_ALIGN).ok_or_else(too_big)?;
        let size = blocks.checked_mul(BLOCK_BYTES).and_then(|body| body.checked_add(body_offset)).ok_or_else(too_big)?;
        Ok(Self { row_blocks, body_offset, size })
    }

    /// Header and body, in bytes
    pub fn size(self) -> u32 {
        self.size
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Memory {
    /// Rows `stride` bytes apart
    Linear { stride: u32 },
    /// Compressed, as only a render target can be
    Afbc(AfbcLayout),
}

#[derive(Clone, Copy, Debug)]
pub struct Image {
    format: ImageFormat,
    base: u64,
    width: u32,
    height: u32,
    memory: Memory,
}

impl Image {
    pub fn rgba8(base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        Self::new(ImageFormat::Rgba8, base, width, height, stride)
    }

    /// A linear image.
    pub fn new(format: ImageFormat, base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        check_sides(width, height)?;
        ensure!(base.is_multiple_of(ROW_ALIGN.into()), "image address {base:#x} isn't {ROW_ALIGN}-byte aligned");
        ensure!(stride.is_multiple_of(ROW_ALIGN), "a stride of {stride} isn't a multiple of {ROW_ALIGN}");
        ensure!(stride >= width * format.bytes(), "a stride of {stride} is too short for {width} pixels");
        Ok(Self { format, base, width, height, memory: Memory::Linear { stride } })
    }

    /// A compressed image, laid out from `base` as `AfbcLayout` says. Only a pass can draw into it:
    /// shaders can't read it.
    pub fn afbc(format: ImageFormat, base: u64, width: u32, height: u32) -> Result<Self> {
        check_sides(width, height)?;
        ensure!(format.can_compress(), "{format:?} images can't be compressed");
        ensure!(base.is_multiple_of(AFBC_ALIGN.into()), "compressed image address {base:#x} isn't {AFBC_ALIGN}-byte aligned");
        Ok(Self { format, base, width, height, memory: Memory::Afbc(AfbcLayout::new(width, height)?) })
    }

    pub(crate) fn format(&self) -> ImageFormat {
        self.format
    }

    /// Where its linear pixels are, and how far apart its rows are, for a shader to read it.
    pub(crate) fn linear(&self) -> Result<(u64, u32)> {
        match self.memory {
            Memory::Linear { stride } => Ok((self.base, stride)),
            Memory::Afbc(_) => bail!("shaders can't read a compressed image"),
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

fn check_sides(width: u32, height: u32) -> Result<()> {
    let sides = 1..=1 << 16;
    ensure!(sides.contains(&width) && sides.contains(&height), "an image can't be {width}x{height}");
    Ok(())
}

/// Where each sample is in its pixel, in 256ths, with the origin at index 32. Only the first sample
/// and the origin are used without multisampling.
pub fn sample_locations() -> [u32; 64] {
    const CENTRE: u32 = 128 << 16 | 128;
    let mut table = [0; 64];
    table[0] = CENTRE;
    table[32] = CENTRE;
    table
}

/// Clears what's in both `area` and its fragment job's tiles to `colour`, then draws what `tiler` has
/// binned. `colour` is always RGBA, with 255 as 1.
pub fn clear(
    image: &Image,
    area: Area,
    colour: [u8; 4],
    sample_locations: GpuPtr<[u32; 64]>,
    tiler: Option<GpuPtr<tiler::Context>>,
) -> Result<Framebuffer> {
    const TILE_PIXELS: u32 = TILE * TILE;
    let parameters = FramebufferParameters {
        sample_locations: sample_locations.address(),
        width: image.width,
        height: image.height,
        bound_min_x: area.min[0],
        bound_min_y: area.min[1],
        bound_max_x: area.max[0],
        bound_max_y: area.max[1],
        tie_break_rule: TieBreakRule::Minus180In0Out,
        effective_tile_size: TILE_PIXELS,
        render_target_count: RENDER_TARGETS,
        color_buffer_allocation: TILE_PIXELS * image.format.bytes(),
        z_internal_format: ZInternalFormat::D24,
        tiler: tiler.map_or(0, GpuPtr::address),
        ..FramebufferParameters::default()
    };
    let channels = match image.format {
        ImageFormat::Rgba8 | ImageFormat::Rgba16F => [Channel::R, Channel::G, Channel::B, Channel::A],
        ImageFormat::Bgra8 => [Channel::B, Channel::G, Channel::R, Channel::A],
    };
    let (internal_format, writeback_format) = match image.format {
        ImageFormat::Rgba8 | ImageFormat::Bgra8 => {
            (ColorBufferInternalFormat::R8G8B8A8, ColorFormat::R8G8B8A8)
        }
        ImageFormat::Rgba16F => (ColorBufferInternalFormat::Raw64, ColorFormat::Raw64),
    };
    let clear = image.format.clear(colour)?;
    // Without clean tile writes, tiles nothing was drawn in aren't written back.
    let target = match image.memory {
        Memory::Linear { stride } => RenderTarget::Rgb(RgbRenderTarget {
            internal_format,
            write_enable: true,
            writeback_format,
            writeback_block_format: BlockFormat::Linear,
            clean_tile_write_enable: true,
            writeback_buffer: RtBuffer { base: image.base, row_stride: stride, surface_stride: 0 },
            clear,
            ..RgbRenderTarget::new(channels)
        }),
        // As Mesa's `pan_emit_afbc_color_attachment` fills it on v7. A block is a tile, so no tile
        // shares one, and the issue order needn't change.
        Memory::Afbc(layout) => RenderTarget::AfbcRgb(AfbcRgbRenderTarget {
            internal_format,
            write_enable: true,
            writeback_format,
            writeback_block_format: BlockFormat::Afbc,
            clean_tile_write_enable: true,
            header: image.base,
            row_stride: layout.row_blocks,
            yuv_transform: true,
            body: image.base + u64::from(layout.body_offset),
            clear,
            ..AfbcRgbRenderTarget::new(channels)
        }),
    };

    let mut words = [0; FRAMEBUFFER_WORDS + RENDER_TARGET_WORDS];
    let (framebuffer, targets) = words.split_at_mut(FRAMEBUFFER_WORDS);
    framebuffer.copy_from_slice(&v7::Framebuffer { parameters }.pack()?);
    targets.copy_from_slice(&target.pack()?);
    Ok(words)
}

/// How a fragment job points at a framebuffer with one render target.
pub fn tagged(framebuffer: GpuPtr<Framebuffer>) -> Result<u64> {
    let pointer = FramebufferPointer {
        render_target_count: RENDER_TARGETS,
        pointer: framebuffer.address(),
        ..FramebufferPointer::default()
    };
    let [low, high] = pointer.pack()?;
    Ok(u64::from(high) << 32 | u64::from(low))
}

/// Pixels of an image, both ends included. The GPU cuts a pass off at exactly these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    min: [u32; 2],
    max: [u32; 2],
}

impl Area {
    pub fn all(image: &Image) -> Self {
        Self { min: [0, 0], max: [image.width - 1, image.height - 1] }
    }

    pub fn new(image: &Image, min: [u32; 2], max: [u32; 2]) -> Result<Self> {
        let inside = max[0] < image.width && max[1] < image.height;
        ensure!(
            inside && min[0] <= max[0] && min[1] <= max[1],
            "{min:?} to {max:?} isn't an area of a {}x{} image",
            image.width,
            image.height
        );
        Ok(Self { min, max })
    }

    pub fn min(self) -> [u32; 2] {
        self.min
    }

    pub fn max(self) -> [u32; 2] {
        self.max
    }

    pub fn tiles(self) -> Tiles {
        Tiles { min: self.min.map(|p| p / TILE), max: self.max.map(|p| p / TILE) }
    }
}

/// The tiles a fragment job covers, both ends included. The GPU widens them to whole 32x32 pixel
/// squares, so only an `Area` cuts a pass off exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tiles {
    pub min: [u32; 2],
    pub max: [u32; 2],
}

/// Which `MAP_CELL` squares a fragment job covers, a bit each, with rows `STRIDE` bytes apart.
pub struct TileMap;

impl TileMap {
    pub const STRIDE: u32 = 64;

    pub fn pack(image: &Image, enabled: impl Fn(u32, u32) -> bool) -> Result<Vec<u32>> {
        let [columns, rows] = [image.width, image.height].map(|side| side.div_ceil(MAP_CELL));
        ensure!(columns <= Self::STRIDE * 8, "{columns} columns don't fit a tile map row");
        let row_words = Self::STRIDE / 4;
        let mut words = vec![0; (row_words * rows) as usize];
        for y in 0..rows {
            for x in (0..columns).filter(|&x| enabled(x, y)) {
                words[(y * row_words + x / 32) as usize] |= 1 << (x % 32);
            }
        }
        Ok(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_packs_as_mesa_packs_it() {
        let image = Image::rgba8(0x7_1234_5000, 200, 120, 1024).unwrap();
        let area = Area::new(&image, [37, 21], [90, 50]).unwrap();
        let colour = [0x11, 0x22, 0x33, 0x44];
        let words = clear(&image, area, colour, GpuPtr::new(0x7_0000_0100), None).unwrap();
        let mut expected = [0; 48];
        expected[4] = 0x0000_0100;
        expected[5] = 7;
        expected[8] = 0x0077_00c7;
        expected[9] = 0x0015_0025;
        expected[10] = 0x0032_005a;
        expected[11] = 0x0100_1080;
        expected[12] = 0x0001_0000;
        expected[32] = 0x0400_0000;
        expected[33] = 0x8688_0299;
        expected[40] = 0x1234_5000;
        expected[41] = 7;
        expected[42] = 1024;
        expected[44..48].fill(0x4433_2211);
        assert_eq!(words, expected);
        assert_eq!(area.tiles(), Tiles { min: [2, 1], max: [5, 3] });
        assert_eq!(Area::all(&image).tiles(), Tiles { min: [0, 0], max: [12, 7] });
    }

    #[test]
    fn a_bgra_image_only_swaps_red_and_blue_as_theyre_written() {
        let words = |format| {
            let image = Image::new(format, 0x1000, 200, 120, 1024).unwrap();
            clear(&image, Area::all(&image), [1, 2, 3, 4], GpuPtr::new(0x100), None).unwrap()
        };
        let (rgba, bgra) = (words(ImageFormat::Rgba8), words(ImageFormat::Bgra8));
        let changed: Vec<usize> = (0..rgba.len()).filter(|&i| rgba[i] != bgra[i]).collect();
        assert_eq!(changed, [33]);
        let swizzle = |word: u32| [16, 19, 22, 25].map(|shift| word >> shift & 7);
        assert_eq!((swizzle(rgba[33]), swizzle(bgra[33])), ([0, 1, 2, 3], [2, 1, 0, 3]));
    }

    #[test]
    fn an_rgba16f_image_is_raw_64_bit_pixels() {
        let words = |format| {
            let image = Image::new(format, 0x1000, 100, 120, 1024).unwrap();
            clear(&image, Area::all(&image), [255, 0, 255, 0], GpuPtr::new(0x100), None).unwrap()
        };
        let (rgba8, rgba16f) = (words(ImageFormat::Rgba8), words(ImageFormat::Rgba16F));
        let changed: Vec<usize> = (0..rgba8.len()).filter(|&i| rgba8[i] != rgba16f[i]).collect();
        assert_eq!(changed, [11, 32, 33, 44, 45, 46, 47]);

        let allocation = |words: &Framebuffer| (words[11] >> 24) * 1024;
        assert_eq!((allocation(&rgba8), allocation(&rgba16f)), (1024, 2048));
        assert_eq!(rgba16f[11] & 0x00ff_ffff, rgba8[11] & 0x00ff_ffff, "tiles stay the same size");
        let one = 0x3c00;
        assert_eq!(rgba16f[44..], [one, one, one, one]);
    }

    #[test]
    fn a_compressed_layout_has_a_header_then_a_slot_for_every_block() {
        let panel_canvas = AfbcLayout::new(960, 540).unwrap();
        assert_eq!(panel_canvas, AfbcLayout { row_blocks: 60, body_offset: 32_640, size: 32_640 + 60 * 34 * 1024 });
        let odd = AfbcLayout::new(17, 1).unwrap();
        assert_eq!(odd, AfbcLayout { row_blocks: 2, body_offset: 128, size: 128 + 2 * 1024 });
        assert!(AfbcLayout::new(1 << 16, 1 << 16).is_err(), "too big for 32 bits");
    }

    #[test]
    fn a_compressed_target_writes_its_header_and_body() {
        let base = 0x7_1234_5080;
        let image = Image::afbc(ImageFormat::Bgra8, base, 960, 540).unwrap();
        let words = clear(&image, Area::all(&image), [1, 2, 3, 4], GpuPtr::new(0x100), None).unwrap();
        let linear = Image::new(ImageFormat::Bgra8, base & !0x7f, 960, 540, 3840).unwrap();
        let plain = clear(&linear, Area::all(&linear), [1, 2, 3, 4], GpuPtr::new(0x100), None).unwrap();
        assert_eq!(words[..32], plain[..32], "the framebuffer itself is the same");
        assert_eq!(words[33] >> 8 & 0xf, BlockFormat::Afbc as u32);
        assert_eq!(words[33] >> 31, 1, "clean tiles are written");
        assert_eq!([words[36], words[37]], [0x1234_5080, 7], "header");
        assert_eq!(words[38], 60, "header row stride, in blocks");
        assert_eq!(words[39] >> 17 & 1, 1, "YTR");
        let body = base + 32_640;
        assert_eq!([words[40], words[41]], [body as u32, (body >> 32) as u32], "body");
        assert_eq!(words[44..48], plain[44..48], "clear colour");
    }

    #[test]
    fn only_shaders_need_a_linear_image() {
        let image = Image::afbc(ImageFormat::Bgra8, 0x1000, 64, 64).unwrap();
        assert!(image.linear().is_err());
        assert_eq!(Image::rgba8(0x1000, 64, 64, 256).unwrap().linear().unwrap(), (0x1000, 256));
        assert!(Image::afbc(ImageFormat::Rgba16F, 0x1000, 64, 64).is_err(), "only 4-byte pixels compress here");
        assert!(Image::afbc(ImageFormat::Bgra8, 0x1040, 64, 64).is_err(), "not 128-byte aligned");
    }

    #[test]
    fn areas_outside_the_image_or_inside_out_are_refused() {
        let image = Image::rgba8(0x1000, 200, 120, 1024).unwrap();
        assert!(Area::new(&image, [0, 0], [200, 10]).is_err());
        assert!(Area::new(&image, [5, 5], [4, 10]).is_err());
    }

    #[test]
    fn images_the_gpu_cant_write_are_refused() {
        assert!(Image::rgba8(0x1010, 16, 16, 64).is_err());
        assert!(Image::rgba8(0x1000, 16, 16, 100).is_err());
        assert!(Image::rgba8(0x1000, 32, 16, 64).is_err());
        assert!(Image::rgba8(0x1000, 0, 16, 64).is_err());
        assert!(Image::new(ImageFormat::Rgba16F, 0x1000, 16, 16, 64).is_err());
        assert!(Image::new(ImageFormat::Rgba16F, 0x1000, 16, 16, 128).is_ok());
    }

    #[test]
    fn a_tile_map_has_a_bit_for_each_cell() {
        let image = Image::rgba8(0x1000, 1920, 64, 7680).unwrap();
        let words = TileMap::pack(&image, |x, y| (x, y) == (33, 0) || (x, y) == (0, 1)).unwrap();
        assert_eq!(words.len(), 32);
        assert_eq!((words[1], words[16]), (2, 1));
        assert_eq!(words.iter().map(|w| w.count_ones()).sum::<u32>(), 2);
    }
}
