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
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::driver_crashes::{Crashes, Records};
use crate::{BackgroundDriver, Drivers, WidgetDriver, trial, update};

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

/// A reboot clears /run.
const RUNNING_MARKER: &str = "/run/glassdeck-mali-running";
const CRASHES_FILE: &str = "mali-crashes.json";
/// A receiver that runs this long clears the crashes before it.
const CRASHES_FORGIVEN_AFTER: Duration = Duration::from_secs(60 * 60);

/// Our own driver for widgets, canvases and images if a trial is due. Otherwise, ARM's draws canvases
/// and images, and `usual`
/// draws widgets, unless that's ours and it keeps crashing.
pub fn drivers(usual: WidgetDriver, state: &Path) -> Drivers {
    let driver = trial::take(Path::new(TRIAL_MARKER), usual).unwrap_or_else(|e| {
        // Trying it anyway could try it again at every start.
        eprintln!("error: not trying our own GPU driver: {e:#}");
        usual
    });
    let widgets = match (usual, driver) {
        (WidgetDriver::Gl, WidgetDriver::Mali) => {
            println!("Trying our own GPU driver for widgets, canvases and images until the receiver next starts");
            return Drivers { widgets: WidgetDriver::Mali, backgrounds: BackgroundDriver::Mali };
        }
        (WidgetDriver::Mali, WidgetDriver::Mali) => unless_it_keeps_crashing(state).unwrap_or_else(|e| {
            // Without a record, it could crash at every start.
            eprintln!("error: can't keep track of crashes, so ARM's driver draws the widgets: {e:#}");
            WidgetDriver::Gl
        }),
        (_, WidgetDriver::Gl) => driver,
    };
    Drivers { widgets, backgrounds: BackgroundDriver::Gl }
}

fn unless_it_keeps_crashing(state: &Path) -> Result<WidgetDriver> {
    let records = Records { running: RUNNING_MARKER.into(), crashes: state.join(CRASHES_FILE) };
    let build = update::running_build()?;
    let crashes = records.crashes_at_start(&build)?;
    records.record_start(&crashes)?;
    if !crashes.allow_ours() {
        eprintln!("error: the receiver crashed {} times with our own GPU driver, so ARM's draws the widgets until a receiver is installed", crashes.count());
        return Ok(WidgetDriver::Gl);
    }
    if crashes.count() > 0 {
        eprintln!("error: the receiver has crashed with our own GPU driver; crashes so far: {}", crashes.count());
        thread::Builder::new().name("crashes".into()).spawn(move || {
            thread::sleep(CRASHES_FORGIVEN_AFTER);
            if let Err(e) = records.save(&Crashes::none(&build)) {
                eprintln!("error: clearing the crashes with our own GPU driver: {e:#}");
            }
        })?;
    }
    Ok(WidgetDriver::Mali)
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
