//! Mali v7 jobs, laid out as in Mesa's `src/panfrost/genxml/v7.xml`.

pub const ALIGN: usize = 64;

pub const EXCEPTION_STATUS_WORD: usize = 0;
pub const FAULT_POINTER_WORDS: [usize; 2] = [2, 3];

const IS_64B: u32 = 1;
const TYPE_WRITE_VALUE: u32 = 2;
const IMMEDIATE_64: u32 = 7;

/// A one-job chain that writes `value` at GPU address `target`.
pub fn write_value(target: u64, value: u64) -> [u32; 16] {
    const FIRST_INDEX: u32 = 1;
    let mut job = [0; 16];
    job[4] = IS_64B | TYPE_WRITE_VALUE << 1 | FIRST_INDEX << 16;
    [job[8], job[9]] = halves(target);
    job[10] = IMMEDIATE_64;
    [job[12], job[13]] = halves(value);
    job
}

fn halves(value: u64) -> [u32; 2] {
    [value as u32, (value >> 32) as u32]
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
}
