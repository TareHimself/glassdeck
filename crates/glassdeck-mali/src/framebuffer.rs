//! v7 framebuffer descriptors, filled in as Mesa's `pan_emit_fbd` does for a pass that draws nothing.

use anyhow::{Result, ensure};

use crate::ptr::GpuPtr;

pub const TILE: u32 = 16;
/// A tile-enable map has one bit for each square of this many pixels.
pub const MAP_CELL: u32 = 32;
const ROW_ALIGN: u32 = 64;

const PARAMETER_WORDS: usize = 32;
const RENDER_TARGET_WORDS: usize = 16;
/// The framebuffer, then its one render target.
pub type Framebuffer = [u32; PARAMETER_WORDS + RENDER_TARGET_WORDS];

const FRAMEBUFFER_TAG: u64 = 1;

/// A linear RGBA8 image.
#[derive(Clone, Copy, Debug)]
pub struct Image {
    base: u64,
    width: u32,
    height: u32,
    stride: u32,
}

impl Image {
    pub fn rgba8(base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        let sides = 1..=1 << 16;
        ensure!(sides.contains(&width) && sides.contains(&height), "an image can't be {width}x{height}");
        ensure!(base.is_multiple_of(ROW_ALIGN.into()), "image address {base:#x} isn't {ROW_ALIGN}-byte aligned");
        ensure!(stride.is_multiple_of(ROW_ALIGN), "a stride of {stride} isn't a multiple of {ROW_ALIGN}");
        ensure!(stride >= width * 4, "a stride of {stride} is too short for {width} pixels");
        Ok(Self { base, width, height, stride })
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

/// Clears what's in both `area` and its fragment job's tiles to `colour`, as RGBA bytes.
pub fn clear(
    image: &Image,
    area: Area,
    colour: [u8; 4],
    sample_locations: GpuPtr<[u32; 64]>,
) -> Framebuffer {
    const TIE_BREAK_MINUS_180_IN_0_OUT: u32 = 2;
    const LOG2_TILE_PIXELS: u32 = (TILE * TILE).ilog2();
    const COLOUR_BUFFER_KB: u32 = TILE * TILE * 4 / 1024;
    const DEPTH_D24: u32 = 1;
    const INTERNAL_RGBA8: u32 = 1;
    const WRITEBACK_RGBA8: u32 = 19;
    const LINEAR: u32 = 2;
    const RGBA: u32 = 1 << 3 | 2 << 6 | 3 << 9;
    const WRITE: u32 = 1;
    /// Tiles nothing was drawn in are only written back with this set.
    const CLEAN_TILE_WRITE: u32 = 1 << 31;

    let mut words = [0; PARAMETER_WORDS + RENDER_TARGET_WORDS];
    [words[4], words[5]] = halves(sample_locations.address());
    words[8] = (image.height - 1) << 16 | (image.width - 1);
    words[9] = area.min[1] << 16 | area.min[0];
    words[10] = area.max[1] << 16 | area.max[0];
    words[11] = TIE_BREAK_MINUS_180_IN_0_OUT << 6 | LOG2_TILE_PIXELS << 9 | COLOUR_BUFFER_KB << 24;
    words[12] = DEPTH_D24 << 16;

    let target = &mut words[PARAMETER_WORDS..];
    target[0] = INTERNAL_RGBA8 << 26;
    target[1] = WRITE | WRITEBACK_RGBA8 << 3 | LINEAR << 8 | RGBA << 16 | CLEAN_TILE_WRITE;
    [target[8], target[9]] = halves(image.base);
    target[10] = image.stride;
    target[12..16].fill(u32::from_le_bytes(colour));
    words
}

/// How a fragment job points at a framebuffer with one render target.
pub fn tagged(framebuffer: GpuPtr<Framebuffer>) -> u64 {
    framebuffer.address() | FRAMEBUFFER_TAG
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

pub(crate) fn halves(value: u64) -> [u32; 2] {
    [value as u32, (value >> 32) as u32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_packs_as_mesa_packs_it() {
        let image = Image::rgba8(0x7_1234_5000, 200, 120, 1024).unwrap();
        let area = Area::new(&image, [37, 21], [90, 50]).unwrap();
        let words = clear(&image, area, [0x11, 0x22, 0x33, 0x44], GpuPtr::new(0x7_0000_0100));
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
