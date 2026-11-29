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
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::thread;

use anyhow::{Context, Result};

use crate::gpu_driver::{DriverChoice, Files, GpuDriver, Run, STARTING_FOR};
use crate::update;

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

pub const DEFAULT_GPU_DRIVER: GpuDriver = GpuDriver::Ours;

const RECORD_FILE: &str = "gpu-driver.json";
/// Where the launcher adds crashes too. It isn't an option, as a launcher from before an update stays
/// running until the keyboard restarts.
const DRIVER_LOG: &str = "/home/root/glassdeck/gpu-driver.log";
/// Different each time the keyboard starts
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";
const KERNEL_LINES: usize = 40;

/// `wanted`, unless it's ours and it failed before. Must come before our driver is used.
pub fn gpu_driver(wanted: GpuDriver, state: &Path) -> Result<Arc<DriverChoice>> {
    Ok(match wanted {
        GpuDriver::Arms => DriverChoice::arms(),
        GpuDriver::Ours => our_driver(state).unwrap_or_else(|e| {
            // Without a record, it could fail again at every start.
            eprintln!("error: using ARM's GPU driver, as we can't keep track of whether our own fails: {e:#}");
            DriverChoice::arms()
        }),
    })
}

fn our_driver(state: &Path) -> Result<Arc<DriverChoice>> {
    let boot = std::fs::read_to_string(BOOT_ID).with_context(|| format!("reading {BOOT_ID}"))?;
    let run = Run { build: update::running_build()?, boot: boot.trim().into() };
    let files = Files { record: state.join(RECORD_FILE), log: DRIVER_LOG.into(), diagnostics };
    let choice = DriverChoice::ours_unless_it_failed(run, files)?;
    let started = Arc::clone(&choice);
    thread::Builder::new().name("gpu driver".into()).spawn(move || {
        thread::sleep(STARTING_FOR);
        if let Err(e) = started.stayed_up() {
            eprintln!("error: recording that our own GPU driver is still running: {e:#}");
        }
    })?;
    Ok(choice)
}

fn diagnostics() -> String {
    let output = |program: &str, args: &[&str]| match Command::new(program).args(args).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim_end().to_owned(),
        Err(e) => format!("({program} can't run: {e})"),
    };
    let kernel = output("dmesg", &[]);
    let lines: Vec<&str> = kernel.lines().collect();
    let last = lines[lines.len().saturating_sub(KERNEL_LINES)..].join("\n");
    format!("at: {}\n--- the kernel's last messages\n{last}", output("date", &["+%Y-%m-%d %H:%M:%S"]))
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
