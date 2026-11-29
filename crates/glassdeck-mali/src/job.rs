//! Mali v7 jobs, laid out as in Mesa's `src/panfrost/genxml/v7.xml`.

use crate::framebuffer::{self, Framebuffer, TileMap, Tiles, halves};
use crate::ptr::GpuPtr;

pub const ALIGN: usize = 64;
pub type Job = [u32; 16];

pub const EXCEPTION_STATUS_WORD: usize = 0;
pub const FAULT_POINTER_WORDS: [usize; 2] = [2, 3];

const TYPE_WRITE_VALUE: u32 = 2;
const TYPE_FRAGMENT: u32 = 9;

/// A one-job chain that writes `value` at GPU address `target`.
pub fn write_value(target: u64, value: u64) -> Job {
    const IMMEDIATE_64: u32 = 7;
    let mut job = only_job(TYPE_WRITE_VALUE);
    [job[8], job[9]] = halves(target);
    job[10] = IMMEDIATE_64;
    [job[12], job[13]] = halves(value);
    job
}

/// A one-job chain that renders `tiles` of `framebuffer`, or only those `map` enables too.
pub fn fragment(framebuffer: GpuPtr<Framebuffer>, tiles: Tiles, map: Option<GpuPtr<[u32]>>) -> Job {
    const HAS_TILE_MAP: u32 = 1 << 31;
    let mut job = only_job(TYPE_FRAGMENT);
    job[8] = tiles.min[1] << 16 | tiles.min[0];
    job[9] = tiles.max[1] << 16 | tiles.max[0];
    [job[10], job[11]] = halves(framebuffer::tagged(framebuffer));
    if let Some(map) = map {
        job[9] |= HAS_TILE_MAP;
        [job[12], job[13]] = halves(map.address());
        job[14] = TileMap::STRIDE;
    }
    job
}

fn only_job(kind: u32) -> Job {
    const IS_64B: u32 = 1;
    const FIRST_INDEX: u32 = 1;
    let mut job = [0; 16];
    job[4] = IS_64B | kind << 1 | FIRST_INDEX << 16;
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_value_job_matches_v7_xml() {
        let job = write_value(0x0000_007f_1234_5800, 0x0123_4567_89ab_cdef);
        let header = [0, 0, 0, 0, 0x0001_0005, 0, 0, 0];
        let payload = [0x1234_5800, 0x7f, 7, 0, 0x89ab_cdef, 0x0123_4567, 0, 0];
        assert_eq!(job[..8], header);
        assert_eq!(job[8..], payload);
        assert_eq!(size_of_val(&job), ALIGN);
    }

    #[test]
    fn a_fragment_job_matches_v7_xml() {
        let tiles = Tiles { min: [2, 1], max: [12, 7] };
        let framebuffer = GpuPtr::new(0x7_1234_5040);
        let job = fragment(framebuffer, tiles, None);
        assert_eq!(job[..8], [0, 0, 0, 0, 0x0001_0013, 0, 0, 0]);
        assert_eq!(job[8..], [0x0001_0002, 0x0007_000c, 0x1234_5041, 7, 0, 0, 0, 0]);

        let job = fragment(framebuffer, tiles, Some(GpuPtr::new(0x7_0000_0100)));
        assert_eq!(job[8..], [0x0001_0002, 0x8007_000c, 0x1234_5041, 7, 0x100, 7, 64, 0]);
    }
}
