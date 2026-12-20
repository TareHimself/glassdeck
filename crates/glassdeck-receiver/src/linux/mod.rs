mod aio;
mod compositor;
mod doorbell;
mod mpp;
mod renderer;
mod running;
mod scanner_uart;
mod canvas;
mod key_effects;
mod usb_link;
mod widget_painter;

use anyhow::{Context, Result};


pub use compositor::{Compositor, Registrar};
pub use doorbell::Doorbell;
pub use mpp::Decoder;
pub use canvas::{BuiltInCanvas, CanvasBackground, HostCanvasScript, ImageBackground};
pub use renderer::KeySink;
pub use usb_link::start_usb_link;
pub use scanner_uart::follow_scanner;
pub use key_effects::KeyEffects;

pub const DEFAULT_LISTEN: &str = "0.0.0.0:7878";
pub const DEFAULT_PACKAGES: &str = "/var/lib/glassdeck/packages";
pub const DEFAULT_STATE: &str = "/var/lib/glassdeck/state";
/// Shipped beside the receiver, as glassdeck-gpu is
const FONT_FILE: &str = "NotoSansJP-Bold.otf";

/// The font beside the receiver, and its file, which key effect renderers read too.
pub fn default_font() -> Result<(&'static fontdue::Font, Option<std::path::PathBuf>)> {
    let file = std::env::current_exe().context("finding the receiver")?.with_file_name(FONT_FILE);
    Ok((crate::kept_for_good(crate::load_font(&file)?), Some(file)))
}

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

pub use running::{report as report_running_build, report_pc_connected};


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
