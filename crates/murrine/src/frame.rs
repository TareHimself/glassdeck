use anyhow::{Result, ensure};

use crate::kbase::{Kbase, Memory};
use crate::ptr::GpuPtr;

/// Every descriptor's alignment, and a cache line. Canvases' GPU code also relies on this for their
/// inputs: it's what glassdeck-shaderc's `--aligned-pointers` promises.
pub const ALIGN: usize = 64;

/// What one frame's jobs use, packed into one allocation and reused once they've finished.
pub struct Frame<'a> {
    memory: Memory<'a>,
    used: usize,
}

impl<'a> Frame<'a> {
    pub fn new(gpu: &'a Kbase, pages: usize) -> Result<Self> {
        Ok(Self { memory: gpu.alloc(pages)?, used: 0 })
    }

    pub fn push<const N: usize>(&mut self, words: &[u32; N]) -> Result<GpuPtr<[u32; N]>> {
        Ok(GpuPtr::new(self.place(words)?))
    }

    pub fn push_slice(&mut self, words: &[u32]) -> Result<GpuPtr<[u32]>> {
        Ok(GpuPtr::new(self.place(words)?))
    }

    /// Zeroed space for the GPU to write.
    pub fn reserve(&mut self, bytes: u32) -> Result<GpuPtr<[u32]>> {
        self.push_slice(&vec![0; bytes.div_ceil(4) as usize])
    }

    /// # Safety
    /// Every job that uses this frame must have finished.
    pub unsafe fn reset(&mut self) {
        self.used = 0;
    }

    /// What's now at `at`, such as a job's status once it has finished.
    pub fn read<const N: usize>(&self, at: GpuPtr<[u32; N]>) -> [u32; N] {
        let offset = (at.address() - self.memory.gpu_address(0)) as usize;
        std::array::from_fn(|i| self.memory.read_u32(offset + i * 4))
    }

    fn place(&mut self, words: &[u32]) -> Result<u64> {
        let offset = self.used.next_multiple_of(ALIGN);
        let end = offset + size_of_val(words);
        ensure!(end <= self.memory.len(), "a frame's {} bytes are full", self.memory.len());
        self.memory.write_u32s(offset, words);
        self.used = end;
        Ok(self.memory.gpu_address(offset))
    }
}
