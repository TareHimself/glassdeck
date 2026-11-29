use anyhow::Result;

use crate::framebuffer::{self, Framebuffer, TileMap, Tiles};
use crate::ptr::GpuPtr;
use crate::v7::{
    FragmentJob, FragmentJobPayload, JobHeader, JobType, WriteValueJob, WriteValueJobPayload,
    WriteValueType,
};

pub const ALIGN: usize = 64;
pub type Job = [u32; 16];

pub const EXCEPTION_STATUS_WORD: usize = 0;
pub const FAULT_POINTER_WORDS: [usize; 2] = [2, 3];

/// A one-job chain that writes `value` at GPU address `target`.
pub fn write_value(target: u64, value: u64) -> Result<Job> {
    let packed = WriteValueJob {
        header: only_job(JobType::WriteValue),
        payload: WriteValueJobPayload {
            address: target,
            immediate_value: value,
            ..WriteValueJobPayload::new(WriteValueType::Immediate64)
        },
    }
    .pack()?;
    let mut job = [0; ALIGN / 4];
    job[..packed.len()].copy_from_slice(&packed);
    Ok(job)
}

/// A one-job chain that renders `tiles` of `framebuffer`, or only those `map` enables too.
pub fn fragment(
    framebuffer: GpuPtr<Framebuffer>,
    tiles: Tiles,
    map: Option<GpuPtr<[u32]>>,
) -> Result<Job> {
    let payload = FragmentJobPayload {
        bound_min_x: tiles.min[0],
        bound_min_y: tiles.min[1],
        bound_max_x: tiles.max[0],
        bound_max_y: tiles.max[1],
        framebuffer: framebuffer::tagged(framebuffer)?,
        ..FragmentJobPayload::default()
    };
    let payload = match map {
        None => payload,
        Some(map) => FragmentJobPayload {
            has_tile_enable_map: true,
            tile_enable_map: map.address(),
            tile_enable_map_row_stride: TileMap::STRIDE,
            ..payload
        },
    };
    Ok(FragmentJob { header: only_job(JobType::Fragment), payload }.pack()?)
}

fn only_job(kind: JobType) -> JobHeader {
    const FIRST_INDEX: u32 = 1;
    JobHeader { r#type: kind, index: FIRST_INDEX, ..JobHeader::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_value_job_matches_v7_xml() {
        let job = write_value(0x0000_007f_1234_5800, 0x0123_4567_89ab_cdef).unwrap();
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
        let job = fragment(framebuffer, tiles, None).unwrap();
        assert_eq!(job[..8], [0, 0, 0, 0, 0x0001_0013, 0, 0, 0]);
        assert_eq!(job[8..], [0x0001_0002, 0x0007_000c, 0x1234_5041, 7, 0, 0, 0, 0]);

        let job = fragment(framebuffer, tiles, Some(GpuPtr::new(0x7_0000_0100))).unwrap();
        assert_eq!(job[8..], [0x0001_0002, 0x8007_000c, 0x1234_5041, 7, 0x100, 7, 64, 0]);
    }
}
