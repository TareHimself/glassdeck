use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

/// `KBASE_GPUPROP_*` in `mali_kbase_ioctl.h`, from the same commit as `abi` and under the same licence,
/// (C) COPYRIGHT 2017-2024 ARM Limited.
mod key {
    pub const L2_LOG2_LINE_SIZE: u32 = 13;
    pub const TILER_BIN_SIZE_BYTES: u32 = 16;
    pub const TILER_MAX_ACTIVE_LEVELS: u32 = 17;
    pub const RAW_SHADER_PRESENT: u32 = 25;
    pub const RAW_MMU_FEATURES: u32 = 32;
    pub const RAW_TILER_FEATURES: u32 = 51;
    pub const RAW_GPU_ID: u32 = 55;
    pub const TLS_ALLOC: u32 = 84;
}

/// The GPU_ID register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuId(pub u64);

impl GpuId {
    fn bits(self, low: u32, count: u32) -> u32 {
        ((self.0 >> low) & ((1 << count) - 1)) as u32
    }

    /// kbase's product ID, a byte each: arch major, minor, revision, then product.
    pub fn product(self) -> u32 {
        self.bits(28, 4) << 24 | self.bits(24, 4) << 16 | self.bits(20, 4) << 8 | self.bits(16, 4)
    }

    /// (r, p), as in r1p0.
    pub fn revision(self) -> (u32, u32) {
        (self.bits(12, 4), self.bits(4, 8))
    }
}

pub const MALI_G52_R1: u32 = 0x0704_0002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuProps {
    pub gpu_id: GpuId,
    pub shader_present: u64,
    pub va_bits: u8,
    pub pa_bits: u8,
    pub l2_line_bytes: u32,
    pub tiler_features: u32,
    pub tiler_bin_bytes: u32,
    pub tiler_max_active_levels: u32,
    /// How many threads can have a stack at once. If the GPU doesn't say, kbase gives its most threads.
    pub stacks_per_core: u32,
}

impl GpuProps {
    pub fn cores(&self) -> u32 {
        self.shader_present.count_ones()
    }

    /// One more than the highest core's number, counting any missing ones.
    pub fn core_numbers(&self) -> u32 {
        u64::BITS - self.shader_present.leading_zeros()
    }

    /// Reads GET_GPUPROPS' packed pairs: a u32 of `key << 2 | log2(value size)`, then the value.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let values = values(bytes)?;
        let get = |key: u32| {
            values.get(&key).copied().with_context(|| format!("kbase didn't report GPU property {key}"))
        };
        let get_u32 = |key: u32| -> Result<u32> {
            u32::try_from(get(key)?).with_context(|| format!("GPU property {key} is too big"))
        };
        let mmu = get(key::RAW_MMU_FEATURES)?;
        let line = get_u32(key::L2_LOG2_LINE_SIZE)?;
        Ok(Self {
            gpu_id: GpuId(get(key::RAW_GPU_ID)?),
            shader_present: get(key::RAW_SHADER_PRESENT)?,
            va_bits: mmu as u8,
            pa_bits: (mmu >> 8) as u8,
            l2_line_bytes: 1u32
                .checked_shl(line)
                .with_context(|| format!("an L2 line can't be 2^{line} bytes"))?,
            tiler_features: get_u32(key::RAW_TILER_FEATURES)?,
            tiler_bin_bytes: get_u32(key::TILER_BIN_SIZE_BYTES)?,
            tiler_max_active_levels: get_u32(key::TILER_MAX_ACTIVE_LEVELS)?,
            stacks_per_core: get_u32(key::TLS_ALLOC)?,
        })
    }
}

fn values(mut bytes: &[u8]) -> Result<BTreeMap<u32, u64>> {
    let mut values = BTreeMap::new();
    while !bytes.is_empty() {
        let Some((head, rest)) = bytes.split_first_chunk::<4>() else {
            bail!("the GPU properties end inside a key");
        };
        let head = u32::from_le_bytes(*head);
        let (key, size) = (head >> 2, 1 << (head & 3));
        let Some((value, rest)) = rest.split_at_checked(size) else {
            bail!("the GPU properties end inside property {key}");
        };
        let mut wide = [0; 8];
        wide[..size].copy_from_slice(value);
        values.insert(key, u64::from_le_bytes(wide));
        bytes = rest;
    }
    Ok(values)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn pair(key: u32, log2_size: u32, value: u64) -> Vec<u8> {
        let mut out = (key << 2 | log2_size).to_le_bytes().to_vec();
        out.extend_from_slice(&value.to_le_bytes()[..1 << log2_size]);
        out
    }

    fn report() -> Vec<u8> {
        [
            pair(key::L2_LOG2_LINE_SIZE, 0, 6),
            pair(key::TILER_BIN_SIZE_BYTES, 2, 512),
            pair(key::TILER_MAX_ACTIVE_LEVELS, 2, 8),
            pair(key::RAW_SHADER_PRESENT, 3, 1),
            pair(key::RAW_MMU_FEATURES, 2, 0x2830),
            pair(key::RAW_TILER_FEATURES, 2, 0x809),
            pair(key::RAW_GPU_ID, 3, 0x7402_1000),
            pair(key::TLS_ALLOC, 2, 768),
            pair(999, 1, 7),
        ]
        .concat()
    }

    pub fn props() -> GpuProps {
        GpuProps::parse(&report()).unwrap()
    }

    #[test]
    fn packed_properties_parse_at_every_value_size() {
        let props = GpuProps::parse(&report()).unwrap();
        assert_eq!(props.cores(), 1);
        assert_eq!((props.va_bits, props.pa_bits), (48, 40));
        assert_eq!((props.l2_line_bytes, props.tiler_bin_bytes), (64, 512));
        assert_eq!(props.gpu_id.0, 0x7402_1000);
        assert_eq!((props.core_numbers(), props.stacks_per_core), (1, 768));
    }

    #[test]
    fn the_gpu_id_register_decodes_to_what_kbase_prints() {
        let id = GpuId(0x7402_1000);
        assert_eq!(id.product(), MALI_G52_R1);
        assert_eq!(id.revision(), (1, 0));
    }

    #[test]
    fn cut_off_or_missing_properties_are_errors() {
        let whole = report();
        assert!(GpuProps::parse(&whole[..whole.len() - 1]).is_err());
        assert!(GpuProps::parse(&whole[..2]).is_err());
        assert!(GpuProps::parse(&[]).is_err());
    }
}
