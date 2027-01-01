//! Murrine, our own driver for the keyboard's Mali-G52, through ARM's kernel driver (kbase).

pub mod abi;
pub mod counters;
pub mod draw;
pub mod framebuffer;
pub mod half;
pub mod job;
mod linked;
pub mod pipeline;
pub mod program;
pub mod props;
mod ptr;
pub mod stack;
pub mod texture;
pub mod tiler;
pub mod v7;

#[cfg(target_os = "linux")]
mod counter_reader;
#[cfg(target_os = "linux")]
mod fence;
#[cfg(target_os = "linux")]
pub mod frame;
#[cfg(target_os = "linux")]
mod kbase;
#[cfg(target_os = "linux")]
pub mod pass;
#[cfg(target_os = "linux")]
mod unfreed;

#[cfg(target_os = "linux")]
pub use counter_reader::CounterReader;
#[cfg(target_os = "linux")]
pub use fence::{Fence, FenceState};
#[cfg(target_os = "linux")]
pub use frame::Frame;
#[cfg(target_os = "linux")]
pub use kbase::{Code, Imported, Kbase, Memory, Running};
pub use linked::{Ended, LinkedWork, Work};
pub use ptr::GpuPtr;
#[cfg(target_os = "linux")]
pub use unfreed::{Unfreed, take_unfreed};
