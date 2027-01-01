//! A Wallpaper Engine wallpaper (scene, video or web page), rendered live by Wallpaper Engine itself in a hidden window of its own.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::SyncSender;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use glassdeck_wallpaper_engine::{Item, engine};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowLongPtrW,
    SetWindowPos, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows_capture::window::Window;

use glassdeck_capture::audio_mute::ProcessMuted;
use glassdeck_capture::pipeline::{EncoderSettings, FrameSource, Produced, Timing, VideoFormat};
use glassdeck_capture::{EncoderKind, capture_live};

const WINDOW_APPEARS_WITHIN: Duration = Duration::from_secs(15);
const WINDOW_POLL: Duration = Duration::from_millis(100);
/// Far outside any monitor: Wallpaper Engine keeps rendering there, and nobody sees it.
const HIDDEN_AT: (i32, i32) = (-20_000, -20_000);

pub struct SceneSource {
    engine: PathBuf,
    project: PathBuf,
    window_name: String,
    format: VideoFormat,
    settings: EncoderSettings,
    duration: Option<Duration>,
}

impl SceneSource {
    pub fn new(item: &Item, settings: EncoderSettings, duration: Option<Duration>) -> Result<Self> {
        let format = VideoFormat {
            codec: settings.codec,
            width: u16::try_from(settings.width).context("scene too wide")?,
            height: u16::try_from(settings.height).context("scene too tall")?,
        };
        Ok(Self {
            engine: engine::install()?.context("Wallpaper Engine is not installed in any Steam library")?.exe(),
            project: item.dir.join("project.json"),
            window_name: window_name(std::process::id(), OPENED.fetch_add(1, Ordering::Relaxed), &item.id),
            format,
            settings,
            duration,
        })
    }
}

impl FrameSource for SceneSource {
    fn format(&self) -> VideoFormat {
        self.format
    }

    fn timing(&self) -> Timing {
        Timing::Live
    }

    fn run(self: Box<Self>, out: SyncSender<Produced>) -> Result<()> {
        let engine = Engine { exe: &self.engine };
        let scene = engine.open(&self.project, &self.window_name, (self.settings.width, self.settings.height))?;
        // The keyboard has no speakers. Wallpaper Engine's own mute skips windowed wallpapers, so mute its process instead.
        let muted = ProcessMuted::start(scene.window.process_id().context("finding Wallpaper Engine's process")?);
        let captured = capture_live(Window::from_raw_hwnd(scene.window.as_raw_hwnd()), (self.settings.width, self.settings.height), EncoderKind::Gpu, self.settings, self.duration, out);
        if let Err(e) = muted.stop() {
            eprintln!("error: muting Wallpaper Engine: {e:#}");
        }
        captured
    }
}

/// Wallpaper Engine's command line; it only works while Wallpaper Engine is running.
struct Engine<'a> {
    exe: &'a Path,
}

impl Engine<'_> {
    fn control(&self, args: &[&str]) -> Result<()> {
        let status = Command::new(self.exe)
            .arg("-control")
            .args(args)
            .status()
            .with_context(|| format!("running {}", self.exe.display()))?;
        ensure!(status.success(), "Wallpaper Engine refused -control {} ({status})", args.join(" "));
        Ok(())
    }

    fn open(&self, project: &Path, name: &str, size: (u32, u32)) -> Result<OpenScene<'_>> {
        let (width, height) = (size.0.to_string(), size.1.to_string());
        let project = project.to_str().context("scene path is not UTF-8")?;
        self.control(&["openWallpaper", "-file", project, "-playInWindow", name, "-width", &width, "-height", &height])?;
        let scene = OpenScene { engine: self, name: name.to_owned(), window: find_window(name)? };
        hide(scene.window, size)?;
        Ok(scene)
    }
}

struct OpenScene<'a> {
    engine: &'a Engine<'a>,
    name: String,
    window: Window,
}

impl Drop for OpenScene<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.engine.control(&["closeWallpaper", "-location", &self.name]) {
            eprintln!("error: closing the scene window: {e:#}");
        }
    }
}

fn find_window(name: &str) -> Result<Window> {
    let begun = Instant::now();
    loop {
        if let Ok(window) = Window::from_name(name) {
            return Ok(window);
        }
        if begun.elapsed() > WINDOW_APPEARS_WITHIN {
            bail!("Wallpaper Engine opened no window named {name:?}; is it running?");
        }
        thread::sleep(WINDOW_POLL);
    }
}

/// Strips the frame so the window is exactly the scene, keeps it off the taskbar, and moves it off every monitor.
fn hide(window: Window, size: (u32, u32)) -> Result<()> {
    let hwnd = HWND(window.as_raw_hwnd());
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex & !(WS_EX_APPWINDOW.0 as isize)) | WS_EX_TOOLWINDOW.0 as isize);
        SetWindowPos(
            hwnd,
            None,
            HIDDEN_AT.0,
            HIDDEN_AT.1,
            size.0 as i32,
            size.1 as i32,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .context("moving the scene window out of sight")?;
    }
    Ok(())
}

/// Windows opened so far, so a window that's still closing is never mistaken for the next one.
static OPENED: AtomicU32 = AtomicU32::new(0);

/// Unique per program and per opening.
fn window_name(process: u32, opened: u32, item: &str) -> String {
    format!("Glassdeck {process}.{opened} {item}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_openings_share_a_window() {
        assert_ne!(window_name(1, 0, "2927836891"), window_name(2, 0, "2927836891"));
        assert_ne!(window_name(1, 0, "2927836891"), window_name(1, 1, "2927836891"));
    }
}
