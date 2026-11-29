//! How much stack a program's threads get, worked out as Mesa's `pan_scratch.c` and `pan_emit_tls` do.

use anyhow::{Context, Result, ensure};

use crate::props::GpuProps;
use crate::v7::LocalStorage;

pub type ThreadStorage = [u32; LocalStorage::SIZE / 4];

/// Keeps the whole stack to a few megabytes.
pub const MAX_BYTES_PER_THREAD: u32 = 4096;
const UNIT: u32 = 16;
const ALIGN: u64 = 4096;

/// Always a power of two, and at least `UNIT` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackSize {
    bytes_per_thread: u32,
}

impl StackSize {
    /// For threads that need `bytes`, or `None` if that's 0.
    pub fn for_threads(bytes: u32) -> Result<Option<Self>> {
        ensure!(bytes <= MAX_BYTES_PER_THREAD, "a thread needs {bytes} bytes of stack, but gets at most {MAX_BYTES_PER_THREAD}");
        Ok((bytes > 0).then(|| Self { bytes_per_thread: bytes.next_power_of_two().max(UNIT) }))
    }

    /// For every thread the GPU can run. Cores pick their part by number, so a gap in the numbers
    /// still takes space.
    pub fn total_bytes(self, props: &GpuProps) -> Result<usize> {
        ensure!(props.stacks_per_core > 0, "the GPU reports no stacks for its threads");
        let threads = props.stacks_per_core.checked_mul(props.core_numbers());
        let bytes = threads.and_then(|threads| threads.checked_mul(self.bytes_per_thread));
        Ok(bytes.context("the stack is too big")? as usize)
    }

    /// `address` is where the first thread's stack starts.
    pub fn storage(self, address: u64) -> Result<ThreadStorage> {
        ensure!(address != 0 && address.is_multiple_of(ALIGN), "a stack can't start at {address:#x}");
        let tls_size = (self.bytes_per_thread / UNIT).ilog2();
        Ok(LocalStorage { tls_size, tls_base_pointer: address, ..LocalStorage::default() }.pack()?)
    }
}

pub fn no_storage() -> Result<ThreadStorage> {
    Ok(LocalStorage::default().pack()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::tests::props;

    fn size(bytes: u32) -> StackSize {
        StackSize::for_threads(bytes).unwrap().unwrap()
    }

    #[test]
    fn each_thread_gets_a_power_of_two_of_at_least_16_bytes() {
        assert_eq!(StackSize::for_threads(0).unwrap(), None);
        for (needed, given, field) in [(1, 16, 0), (16, 16, 0), (17, 32, 1), (96, 128, 3), (192, 256, 4), (256, 256, 4), (896, 1024, 6)] {
            assert_eq!(size(needed).bytes_per_thread, given, "{needed}");
            assert_eq!(size(needed).storage(0x7_0000_1000).unwrap()[0], field, "{needed}");
        }
        assert!(StackSize::for_threads(MAX_BYTES_PER_THREAD).is_ok());
        assert!(StackSize::for_threads(MAX_BYTES_PER_THREAD + 1).is_err());
    }

    #[test]
    fn theres_room_for_every_thread_up_to_the_highest_core() {
        let one = GpuProps { shader_present: 0b1, stacks_per_core: 768, ..props() };
        assert_eq!(size(192).total_bytes(&one).unwrap(), 256 * 768);
        let gap = GpuProps { shader_present: 0b101, ..one };
        assert_eq!(size(192).total_bytes(&gap).unwrap(), 256 * 768 * 3);
        assert!(size(16).total_bytes(&GpuProps { stacks_per_core: 0, ..one }).is_err());
        assert!(size(4096).total_bytes(&GpuProps { stacks_per_core: u32::MAX, ..one }).is_err());
    }

    #[test]
    fn only_the_size_and_address_differ_from_no_stack() {
        let none = no_storage().unwrap();
        let some = size(192).storage(0x7_1234_5000).unwrap();
        assert_eq!(some[..4], [4, none[1], 0x1234_5000, 7]);
        assert_eq!(some[4..], none[4..]);
    }

    #[test]
    fn a_stack_must_start_on_a_page() {
        assert!(size(16).storage(0x7_0000_0100).is_err());
        assert!(size(16).storage(0).is_err());
    }
}
