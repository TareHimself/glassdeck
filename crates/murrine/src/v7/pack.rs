use std::fmt;

use super::{Channel, Format, RgbComponentOrder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackError {
    pub field: &'static str,
    pub problem: Problem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    TooBig,
    TooSmall,
    NotAMultiple,
    NotAPowerOfTwo,
    NotAPaddedCount,
    NotAMultipleOf1In256,
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let problem = match self.problem {
            Problem::TooBig => "is too big for its field",
            Problem::TooSmall => "is below its field's minimum",
            Problem::NotAMultiple => "isn't a multiple of its field's unit",
            Problem::NotAPowerOfTwo => "isn't a power of two",
            Problem::NotAPaddedCount => {
                "isn't an odd number up to 15, times a power of two up to 2^30"
            }
            Problem::NotAMultipleOf1In256 => "isn't a multiple of 1/256",
        };
        write!(f, "{} {problem}", self.field)
    }
}

impl std::error::Error for PackError {}

/// How texels, attributes and blended pixels are stored, for formats that aren't YUV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat {
    pub format: Format,
    pub order: RgbComponentOrder,
    pub srgb: bool,
}

impl PixelFormat {
    pub(super) fn bits(self) -> u32 {
        self.order as u32 | (self.format as u32) << 12 | u32::from(self.srgb) << 20
    }
}

pub(super) fn swizzle(channels: [Channel; 4]) -> u32 {
    channels.into_iter().rev().fold(0, |bits, channel| bits << 3 | channel as u32)
}

pub(super) struct Bits<'a> {
    words: &'a mut [u32],
    start: usize,
}

pub(super) fn pack<const WORDS: usize>(
    write: impl FnOnce(&mut Bits) -> Result<(), PackError>,
) -> Result<[u32; WORDS], PackError> {
    let mut words = [0; WORDS];
    write(&mut Bits { words: &mut words, start: 0 })?;
    Ok(words)
}

impl Bits<'_> {
    /// The same words, for a nested struct that starts `start` bits into this one.
    pub fn at(&mut self, start: usize) -> Bits<'_> {
        Bits { words: self.words, start: self.start + start }
    }

    pub fn put(
        &mut self,
        field: &'static str,
        start: usize,
        size: u32,
        value: impl Into<u64>,
    ) -> Result<(), PackError> {
        let value = value.into();
        if size < u64::BITS && value >> size != 0 {
            return Err(PackError { field, problem: Problem::TooBig });
        }
        let start = self.start + start;
        let shifted = value << (start % 32);
        self.words[start / 32] |= shifted as u32;
        if start % 32 + size as usize > 32 {
            self.words[start / 32 + 1] |= (shifted >> 32) as u32;
        }
        Ok(())
    }

    pub fn put_encoded(
        &mut self,
        field: &'static str,
        start: usize,
        size: u32,
        encoded: Result<u64, Problem>,
    ) -> Result<(), PackError> {
        let value = encoded.map_err(|problem| PackError { field, problem })?;
        self.put(field, start, size, value)
    }
}

pub(super) fn minus(value: impl Into<u64>, by: u64) -> Result<u64, Problem> {
    value.into().checked_sub(by).ok_or(Problem::TooSmall)
}

pub(super) fn shr(value: impl Into<u64>, shift: u32) -> Result<u64, Problem> {
    align(value, 1 << shift).map(|value| value >> shift)
}

pub(super) fn align(value: impl Into<u64>, alignment: u64) -> Result<u64, Problem> {
    let value = value.into();
    if value.is_multiple_of(alignment) { Ok(value) } else { Err(Problem::NotAMultiple) }
}

pub(super) fn log2(value: impl Into<u64>) -> Result<u64, Problem> {
    let value = value.into();
    if value.is_power_of_two() {
        Ok(value.trailing_zeros().into())
    } else {
        Err(Problem::NotAPowerOfTwo)
    }
}

pub(super) fn padded(value: u32) -> Result<u64, Problem> {
    // Mesa's code for this overflows at 2^31, so it has never been used with that.
    const MAX_SHIFT: u32 = 30;
    let shift = value.trailing_zeros();
    if shift > MAX_SHIFT || value >> shift > 15 {
        return Err(Problem::NotAPaddedCount);
    }
    let odd = value >> shift;
    Ok(u64::from(shift | (odd / 2) << 5))
}

pub(super) fn signed(value: impl Into<i64>, size: u32) -> Result<u64, Problem> {
    let value = value.into();
    let limit = 1 << (size - 1);
    if value < -limit {
        Err(Problem::TooSmall)
    } else if value >= limit {
        Err(Problem::TooBig)
    } else {
        Ok(value as u64 & ((1 << size) - 1))
    }
}

pub(super) fn unsigned_lod(value: f32) -> Result<u64, Problem> {
    u64::try_from(in_256ths(value)?).map_err(|_| Problem::TooSmall)
}

pub(super) fn signed_lod(value: f32, size: u32) -> Result<u64, Problem> {
    signed(in_256ths(value)?, size)
}

fn in_256ths(value: f32) -> Result<i64, Problem> {
    let scaled = value * 256.0;
    if scaled.fract() == 0.0 { Ok(scaled as i64) } else { Err(Problem::NotAMultipleOf1In256) }
}
