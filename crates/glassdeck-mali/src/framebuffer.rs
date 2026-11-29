//! v7 framebuffer descriptors, filled in as Mesa's `pan_emit_fbd` does.

use anyhow::{Result, ensure};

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

/// The order of a pixel's bytes in memory. While it's drawn, a pixel is always RGBA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Rgba,
    /// The display's, which DRM calls ARGB8888
    Bgra,
}

/// A linear image with 8 bits a channel.
#[derive(Clone, Copy, Debug)]
pub struct Image {
    order: ByteOrder,
    base: u64,
    width: u32,
    height: u32,
    stride: u32,
}

impl Image {
    pub fn rgba8(base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        Self::new(ByteOrder::Rgba, base, width, height, stride)
    }

    pub fn new(order: ByteOrder, base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        let sides = 1..=1 << 16;
        ensure!(sides.contains(&width) && sides.contains(&height), "an image can't be {width}x{height}");
        ensure!(base.is_multiple_of(ROW_ALIGN.into()), "image address {base:#x} isn't {ROW_ALIGN}-byte aligned");
        ensure!(stride.is_multiple_of(ROW_ALIGN), "a stride of {stride} isn't a multiple of {ROW_ALIGN}");
        ensure!(stride >= width * 4, "a stride of {stride} is too short for {width} pixels");
        Ok(Self { order, base, width, height, stride })
    }

    pub(crate) fn order(&self) -> ByteOrder {
        self.order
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

/// Clears what's in both `area` and its fragment job's tiles to `colour`, always given as RGBA, then draws
/// what `tiler` has binned.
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
        color_buffer_allocation: TILE_PIXELS * 4,
        z_internal_format: ZInternalFormat::D24,
        tiler: tiler.map_or(0, GpuPtr::address),
        ..FramebufferParameters::default()
    };
    let colour = u32::from_le_bytes(colour);
    let channels = match image.order {
        ByteOrder::Rgba => [Channel::R, Channel::G, Channel::B, Channel::A],
        ByteOrder::Bgra => [Channel::B, Channel::G, Channel::R, Channel::A],
    };
    let target = RenderTarget::Rgb(RgbRenderTarget {
        internal_format: ColorBufferInternalFormat::R8G8B8A8,
        write_enable: true,
        writeback_format: ColorFormat::R8G8B8A8,
        writeback_block_format: BlockFormat::Linear,
        // Without this, tiles nothing was drawn in aren't written back.
        clean_tile_write_enable: true,
        writeback_buffer: RtBuffer { base: image.base, row_stride: image.stride, surface_stride: 0 },
        clear: RtClear { color_0: colour, color_1: colour, color_2: colour, color_3: colour },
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
        let words = |order| {
            let image = Image::new(order, 0x1000, 200, 120, 1024).unwrap();
            clear(&image, Area::all(&image), [1, 2, 3, 4], GpuPtr::new(0x100), None).unwrap()
        };
        let (rgba, bgra) = (words(ByteOrder::Rgba), words(ByteOrder::Bgra));
        let changed: Vec<usize> = (0..rgba.len()).filter(|&i| rgba[i] != bgra[i]).collect();
        assert_eq!(changed, [33]);
        let swizzle = |word: u32| [16, 19, 22, 25].map(|shift| word >> shift & 7);
        assert_eq!((swizzle(rgba[33]), swizzle(bgra[33])), ([0, 1, 2, 3], [2, 1, 0, 3]));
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
