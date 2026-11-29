//! v7 framebuffer descriptors, filled in as Mesa's `pan_emit_fbd` does.

use anyhow::{Result, ensure};

use crate::half;
use crate::ptr::GpuPtr;
use crate::tiler;
use crate::v7::{
    self, BlockFormat, Channel, ColorBufferInternalFormat, ColorFormat, FramebufferParameters,
    FramebufferPointer, RenderTarget, RgbRenderTarget, RtBuffer, RtClear, TieBreakRule,
    ZInternalFormat,
};

pub const TILE: u32 = 16;
/// A tile-enable map has one bit for each square of this many pixels.
pub const MAP_CELL: u32 = 32;
const ROW_ALIGN: u32 = 64;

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

/// A linear image.
#[derive(Clone, Copy, Debug)]
pub struct Image {
    format: ImageFormat,
    base: u64,
    width: u32,
    height: u32,
    stride: u32,
}

impl Image {
    pub fn rgba8(base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        Self::new(ImageFormat::Rgba8, base, width, height, stride)
    }

    pub fn new(format: ImageFormat, base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        let sides = 1..=1 << 16;
        ensure!(sides.contains(&width) && sides.contains(&height), "an image can't be {width}x{height}");
        ensure!(base.is_multiple_of(ROW_ALIGN.into()), "image address {base:#x} isn't {ROW_ALIGN}-byte aligned");
        ensure!(stride.is_multiple_of(ROW_ALIGN), "a stride of {stride} isn't a multiple of {ROW_ALIGN}");
        ensure!(stride >= width * format.bytes(), "a stride of {stride} is too short for {width} pixels");
        Ok(Self { format, base, width, height, stride })
    }

    pub(crate) fn format(&self) -> ImageFormat {
        self.format
    }

    pub(crate) fn base(&self) -> u64 {
        self.base
    }

    pub(crate) fn stride(&self) -> u32 {
        self.stride
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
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
    let target = RenderTarget::Rgb(RgbRenderTarget {
        internal_format,
        write_enable: true,
        writeback_format,
        writeback_block_format: BlockFormat::Linear,
        // Without this, tiles nothing was drawn in aren't written back.
        clean_tile_write_enable: true,
        writeback_buffer: RtBuffer { base: image.base, row_stride: image.stride, surface_stride: 0 },
        clear: image.format.clear(colour)?,
        ..RgbRenderTarget::new(channels)
    });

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
