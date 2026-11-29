mod compositor;
mod doorbell;
mod mpp;
mod renderer;
mod rga;
mod scanner_uart;
mod scanout;
mod canvas;
mod usb_link;
mod web;
mod widget_painter;

use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};

use crate::{WidgetDriver, trial};

pub use compositor::{Compositor, Registrar};
pub use doorbell::Doorbell;
pub use mpp::Decoder;
pub use canvas::{CanvasBackground, FallbackCanvas, ImageBackground};
pub use web::WebBackground;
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

/// The glassdeck-try-mali package makes this. A reboot clears /run.
const TRIAL_MARKER: &str = "/run/glassdeck-try-mali";

/// Our own driver if a trial is due, or else `usual`.
pub fn widget_driver(usual: WidgetDriver) -> WidgetDriver {
    match trial::take(Path::new(TRIAL_MARKER), usual) {
        Ok(driver) => {
            if driver != usual {
                println!("Trying our own GPU driver for widgets until the receiver next starts");
            }
            driver
        }
        // Trying it anyway could try it again at every start.
        Err(e) => {
            eprintln!("error: not trying our own GPU driver: {e:#}");
            usual
        }
    }
}

static TURNER: OnceLock<rga::Turner> = OnceLock::new();

/// Sets the system clock: the keyboard has no battery-backed one, so it starts at 1970 on every boot.
pub fn set_clock(unix_ms: u64) -> Result<()> {
    let at = rustix::time::Timespec { tv_sec: (unix_ms / 1000) as i64, tv_nsec: ((unix_ms % 1000) * 1_000_000) as i64 };
    rustix::time::clock_settime(rustix::time::ClockId::Realtime, at).context("setting the system clock")
}

/// For a turned panel: the video plane can't turn, so every decoded frame is turned as it arrives.
pub fn turn_decoded_video() -> Result<()> {
    let turner = rga::Turner::open().context("setting up the RGA to turn video")?;
    TURNER.set(turner).map_err(|_| anyhow::anyhow!("decoded video is already being turned"))
}

pub fn decoded(picture: mpp::Picture) -> Result<Picture> {
    let picture = match TURNER.get() {
        Some(turner) => picture.turned(turner)?,
        None => picture,
    };
    Ok(Picture::Decoded(picture))
}

pub fn init_decoder_thread() -> Result<()> {
    Ok(())
}
