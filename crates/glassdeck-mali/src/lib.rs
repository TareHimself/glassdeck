//! Our own driver for the keyboard's Mali-G52, through ARM's kernel driver (kbase).

pub mod abi;
pub mod job;
pub mod props;

#[cfg(target_os = "linux")]
mod kbase;
#[cfg(target_os = "linux")]
pub use kbase::{Kbase, Memory};
