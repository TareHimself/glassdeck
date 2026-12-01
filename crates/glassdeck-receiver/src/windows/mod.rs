mod compositor;
mod decode;
mod doorbell;
mod canvas;
mod web;
mod yuv;

use crate::gpu_driver::{DriverChoice, GpuDriver};

pub use compositor::Compositor;
pub use doorbell::Doorbell;
pub use decode::{Decoder, Picture, init_decoder_thread};
pub use canvas::{CanvasBackground, FallbackCanvas, ImageBackground};
pub use web::{Registrar, WebBackground};

pub const DEFAULT_LISTEN: &str = "127.0.0.1:7878";
pub const DEFAULT_PACKAGES: &str = r"C:\ProgramData\Glassdeck\packages";
pub const DEFAULT_STATE: &str = r"C:\ProgramData\Glassdeck\state";

/// Windows stops the other threads before any library cleans up.
pub fn exit_now(status: i32) -> ! {
    std::process::exit(status)
}

/// Only the keyboard's comes from a package.
pub fn report_running_build() {}

/// Only the keyboard has another one.
pub const DEFAULT_GPU_DRIVER: GpuDriver = GpuDriver::Arms;

/// The preview draws with the PC's own driver, which stands in for ARM's.
pub fn gpu_driver(wanted: GpuDriver) -> anyhow::Result<std::sync::Arc<DriverChoice>> {
    anyhow::ensure!(wanted == GpuDriver::Arms, "Murrine only works on the keyboard");
    Ok(DriverChoice::arms())
}

/// The USB link needs FunctionFS, so it only runs on the keyboard.
pub fn start_usb_link(_function: &std::path::Path) -> anyhow::Result<std::sync::Arc<crate::sessions::UsbSessions>> {
    anyhow::bail!("--usb-function only works on the keyboard")
}

/// The desktop window runs on the host itself, whose clock this is.
pub fn set_clock(_unix_ms: u64) -> anyhow::Result<()> {
    anyhow::bail!("the desktop window leaves the host's clock alone")
}

pub fn decoded(picture: Picture) -> anyhow::Result<Picture> {
    Ok(picture)
}

pub fn follow_scanner(_path: std::path::PathBuf, _shift: impl FnMut(bool) + Send + 'static) -> anyhow::Result<()> {
    anyhow::bail!("the key scanner's serial link is only on the keyboard")
}

pub fn turn_decoded_video() -> anyhow::Result<()> {
    anyhow::bail!("the desktop window only shows the panel upright")
}
