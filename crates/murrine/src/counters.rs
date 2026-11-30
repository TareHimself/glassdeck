//! The GPU's performance counters, as kbase's `kinstr_prfcnt` interface gives them
//! (`mali_kbase_hwcnt_reader.h`, from the same commit as `abi` and under the same licence, (C) COPYRIGHT
//! 2015-2023 ARM Limited). They cover the whole GPU, so they also
//! count other programs' work.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Block {
    FrontEnd,
    Tiler,
    Memory,
    ShaderCore,
}

impl Block {
    pub const ALL: [Self; 4] = [Self::FrontEnd, Self::Tiler, Self::Memory, Self::ShaderCore];

    /// `enum prfcnt_block_type`
    pub const fn kind(self) -> u8 {
        match self {
            Self::FrontEnd => 0,
            Self::Tiler => 1,
            Self::Memory => 2,
            Self::ShaderCore => 3,
        }
    }

    fn from_kind(kind: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|block| block.kind() == kind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counter {
    pub name: &'static str,
    pub block: Block,
    pub index: usize,
}

const fn counter(name: &'static str, block: Block, index: usize) -> Counter {
    Counter { name, block, index }
}

/// Where the Mali-G52 keeps these, from `Mali-G52.xml` in ARM's libGPUCounters: see
/// LICENSE.libgpucounters.
pub const G52: [Counter; 29] = [
    counter("GPU_ACTIVE", Block::FrontEnd, 6),
    counter("JS0_JOBS", Block::FrontEnd, 8),
    counter("JS0_ACTIVE", Block::FrontEnd, 10),
    counter("JS1_JOBS", Block::FrontEnd, 16),
    counter("JS1_ACTIVE", Block::FrontEnd, 18),
    counter("CACHE_FLUSH", Block::FrontEnd, 63),
    counter("TILER_ACTIVE", Block::Tiler, 4),
    counter("FRAG_ACTIVE", Block::ShaderCore, 4),
    counter("FRAG_WARPS", Block::ShaderCore, 9),
    counter("FRAG_PARTIAL_WARPS", Block::ShaderCore, 10),
    counter("WARP_REG_SIZE_64", Block::ShaderCore, 17),
    counter("FRAG_PTILES", Block::ShaderCore, 18),
    counter("FRAG_TRANS_ELIM", Block::ShaderCore, 19),
    counter("FULL_QUAD_WARPS", Block::ShaderCore, 21),
    counter("COMPUTE_ACTIVE", Block::ShaderCore, 22),
    counter("COMPUTE_WARPS", Block::ShaderCore, 24),
    counter("EXEC_CORE_ACTIVE", Block::ShaderCore, 26),
    counter("EXEC_INSTR_COUNT", Block::ShaderCore, 28),
    counter("EXEC_INSTR_DIVERGED", Block::ShaderCore, 29),
    counter("EXEC_INSTR_STARVING", Block::ShaderCore, 30),
    counter("TEX_FILT_NUM_OPERATIONS", Block::ShaderCore, 43),
    counter("LS_MEM_READ_FULL", Block::ShaderCore, 44),
    counter("LS_MEM_READ_SHORT", Block::ShaderCore, 45),
    counter("LS_MEM_WRITE_FULL", Block::ShaderCore, 46),
    counter("VARY_INSTR", Block::ShaderCore, 49),
    counter("BEATS_WR_TIB", Block::ShaderCore, 62),
    counter("L2_EXT_READ_BEATS", Block::Memory, 32),
    counter("L2_EXT_AR_STALL", Block::Memory, 33),
    counter("L2_EXT_WRITE_BEATS", Block::Memory, 47),
];

/// The first values in each block are headers, and the rest are its counters.
pub const VALUES_PER_BLOCK: usize = 64;

const END: u16 = 0;
const SAMPLE: u16 = 0x2000;
const CLOCK: u16 = 0x2001;
const BLOCK: u16 = 0x2002;

pub const ITEM_BYTES: usize = 48;
const VALUE_BYTES: usize = 8;
/// `SAMPLE_FLAG_OVERFLOW | SAMPLE_FLAG_ERROR`
const BAD_FLAGS: u32 = 1 | 1 << 30;

/// What the GPU did between two samples. A block's values are added up over all its instances.
#[derive(Debug, PartialEq, Eq)]
pub struct Sample {
    pub nanoseconds: u64,
    blocks: BTreeMap<Block, [u64; VALUES_PER_BLOCK]>,
}

impl Sample {
    /// `buffer` is all of kbase's sample buffer, and this sample's items start at `offset`.
    pub fn parse(buffer: &[u8], offset: usize) -> Result<Self> {
        let mut nanoseconds = None;
        let mut blocks = BTreeMap::new();
        for item in (offset..).step_by(ITEM_BYTES) {
            match u16::from_ne_bytes(bytes(buffer, item)?) {
                END => return Ok(Self { nanoseconds: nanoseconds.context("a counter sample has no times")?, blocks }),
                SAMPLE => {
                    let flags = u32::from_ne_bytes(bytes(buffer, item + 40)?);
                    ensure!(flags & BAD_FLAGS == 0, "kbase couldn't take this counter sample properly: flags {flags:#x}");
                    let [start, end] = [item + 8, item + 16].map(|at| bytes(buffer, at).map(u64::from_ne_bytes));
                    nanoseconds = Some(end?.checked_sub(start?).context("a counter sample ends before it starts")?);
                }
                CLOCK => {}
                BLOCK => {
                    let [kind] = bytes(buffer, item + 8)?;
                    let block = Block::from_kind(kind).with_context(|| format!("unknown counter block {kind}"))?;
                    let values = u32::from_ne_bytes(bytes(buffer, item + 16)?) as usize;
                    let totals = blocks.entry(block).or_insert([0; VALUES_PER_BLOCK]);
                    for (n, total) in totals.iter_mut().enumerate() {
                        *total += u64::from_ne_bytes(bytes(buffer, values + n * VALUE_BYTES)?);
                    }
                }
                other => bail!("unknown counter item {other:#x}"),
            }
        }
        bail!("a counter sample has no end")
    }

    pub fn get(&self, counter: Counter) -> Result<u64> {
        let block = self.blocks.get(&counter.block).with_context(|| format!("no {:?} counters", counter.block))?;
        block.get(counter.index).copied().with_context(|| format!("{} is out of range", counter.name))
    }
}

fn bytes<const N: usize>(buffer: &[u8], at: usize) -> Result<[u8; N]> {
    let end = at.checked_add(N).context("a counter sample's offset is too big")?;
    let found = buffer.get(at..end).with_context(|| format!("a counter sample needs bytes {at} to {end}, of {}", buffer.len()))?;
    Ok(found.try_into()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: usize = 16;
    const VALUES: usize = START + 5 * ITEM_BYTES;

    fn put(buffer: &mut [u8], at: usize, bytes: &[u8]) {
        buffer[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// Two shader cores, whose counters are 1000, 1001... and 2000, 2001...
    fn buffer(flags: u32) -> Vec<u8> {
        let mut buffer = vec![0; VALUES + 2 * VALUES_PER_BLOCK * VALUE_BYTES];
        for (n, kind) in [SAMPLE, CLOCK, BLOCK, BLOCK, END].into_iter().enumerate() {
            put(&mut buffer, START + n * ITEM_BYTES, &kind.to_ne_bytes());
        }
        put(&mut buffer, START + 8, &100u64.to_ne_bytes());
        put(&mut buffer, START + 16, &350u64.to_ne_bytes());
        put(&mut buffer, START + 40, &flags.to_ne_bytes());
        for core in 0..2 {
            let item = START + (2 + core) * ITEM_BYTES;
            let values = VALUES + core * VALUES_PER_BLOCK * VALUE_BYTES;
            put(&mut buffer, item + 8, &[Block::ShaderCore.kind(), core as u8]);
            put(&mut buffer, item + 16, &(values as u32).to_ne_bytes());
            for n in 0..VALUES_PER_BLOCK {
                let value = ((core + 1) * 1000 + n) as u64;
                put(&mut buffer, values + n * VALUE_BYTES, &value.to_ne_bytes());
            }
        }
        buffer
    }

    #[test]
    fn adds_up_every_instance_of_a_block() {
        let sample = Sample::parse(&buffer(0), START).unwrap();
        assert_eq!(sample.nanoseconds, 250);
        assert_eq!(sample.get(counter("instructions", Block::ShaderCore, 28)).unwrap(), 1028 + 2028);
        assert!(sample.get(counter("GPU_ACTIVE", Block::FrontEnd, 6)).is_err());
    }

    #[test]
    fn refuses_a_bad_or_cut_off_sample() {
        for flags in [1, 1 << 30] {
            assert!(Sample::parse(&buffer(flags), START).unwrap_err().to_string().contains("properly"));
        }
        let whole = buffer(0);
        for length in [START + 1, START + 3 * ITEM_BYTES, VALUES, whole.len() - 1] {
            assert!(Sample::parse(&whole[..length], START).is_err(), "{length} bytes");
        }
        assert!(Sample::parse(&whole, usize::MAX - 1).is_err());
    }

    #[test]
    fn refuses_items_and_blocks_it_does_not_know() {
        let mut unknown = buffer(0);
        put(&mut unknown, START + ITEM_BYTES, &0x2003u16.to_ne_bytes());
        assert!(Sample::parse(&unknown, START).is_err());
        let mut unknown = buffer(0);
        put(&mut unknown, START + 2 * ITEM_BYTES + 8, &[9]);
        assert!(Sample::parse(&unknown, START).is_err());
    }

    #[test]
    fn every_counter_has_its_own_place_after_the_headers() {
        for (n, one) in G52.iter().enumerate() {
            assert!((4..VALUES_PER_BLOCK).contains(&one.index), "{}", one.name);
            assert!(G52[..n].iter().all(|other| (other.block, other.index) != (one.block, one.index)), "{}", one.name);
        }
    }
}
