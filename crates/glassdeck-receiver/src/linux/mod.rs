mod aio;
mod compositor;
mod doorbell;
mod mpp;
mod renderer;
mod running;
mod scanner_uart;
mod canvas;
mod usb_link;
mod widget_painter;

use anyhow::{Context, Result};

use crate::gpu_driver::GpuDriver;

pub use compositor::{Compositor, Registrar};
pub use doorbell::Doorbell;
pub use mpp::Decoder;
pub use canvas::{CanvasBackground, FallbackCanvas, ImageBackground};
pub use usb_link::start_usb_link;
pub use scanner_uart::follow_scanner;

pub const DEFAULT_LISTEN: &str = "0.0.0.0:7878";
pub const DEFAULT_PACKAGES: &str = "/var/lib/glassdeck/packages";
pub const DEFAULT_STATE: &str = "/var/lib/glassdeck/state";

/// What the compositor shows: our own decoder's output, or a buffer from a renderer on the keyboard.
pub enum Picture {
    Decoded(mpp::Picture),
    Shared(renderer::SharedPicture),
}

/// Ends the process without running C libraries' exit handlers, which can clean up what other threads
/// are still using and so crash them. The kernel frees everything anyway.
pub fn exit_now(status: i32) -> ! {
    unsafe extern "C" {
        fn _exit(status: i32) -> !;
    }
    // SAFETY: `_exit` has no preconditions, and runs nothing else in this process.
    unsafe { _exit(status) }
}

pub use running::report as report_running_build;

pub const DEFAULT_GPU_DRIVER: GpuDriver = GpuDriver::Murrine;

pub fn gpu_driver(wanted: GpuDriver) -> Result<GpuDriver> {
    Ok(wanted)
}

/// Sets the system clock: the keyboard has no battery-backed one, so it starts at 1970 on every boot.
pub fn set_clock(unix_ms: u64) -> Result<()> {
    let at = rustix::time::Timespec { tv_sec: (unix_ms / 1000) as i64, tv_nsec: ((unix_ms % 1000) * 1_000_000) as i64 };
    rustix::time::clock_settime(rustix::time::ClockId::Realtime, at).context("setting the system clock")
}

/// The display turns decoded pictures as it reads them, so they go as they are.
pub fn decoded(picture: mpp::Picture) -> Picture {
    Picture::Decoded(picture)
}

pub fn init_decoder_thread() -> Result<()> {
    Ok(())
}
