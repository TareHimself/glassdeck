//! The widget area, drawn by the GPU straight into the key layer's buffers: what changed is cleared, and
//! every widget that touches it is drawn again. The labels around the area stay as the CPU wrote them.

use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use glassdeck_gpu::widgets::murrine_display::MurrineDisplay;
use glassdeck_gpu::widgets::plan::Scene;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_widget::Drawn;

/// How often the time the GPU spends on widgets is logged.
const REPORT_EVERY: Duration = Duration::from_secs(10);
/// Longer than any redraw takes, even behind a canvas's
const FENCE_WAIT: Duration = Duration::from_secs(1);

/// What the display must wait for before it shows a buffer the painter drew into.
pub enum Done {
    Now,
    /// The GPU is still drawing; this fence signals when it's done
    After(OwnedFd),
}

/// What drawing the widgets cost the GPU since the last report.
#[derive(Default)]
struct GpuTimes {
    frames: u32,
    total: Duration,
    drawing: Duration,
    /// Of `total`, what this thread actually ran, rather than waited
    cpu: Duration,
    worst: Duration,
    /// Checking that Murrine's redraws worked, which waits if the GPU is still drawing
    checking: Duration,
    worst_check: Duration,
    since: Option<Instant>,
}

pub struct WidgetPainter {
    /// `None` only while it draws, or after it failed
    murrine: Option<&'static mut MurrineDisplay>,
    screen: Screen,
    /// The receiver's CPU time when the GPU times were last reported, to report its share of a core
    cpu_at_report: Option<Duration>,
    turned: bool,
    times: GpuTimes,
}

impl WidgetPainter {
    /// Draws into the two key layer `buffers` at `rect` with Murrine; `turned`: the panel is mounted
    /// upside down, so the widgets are drawn turned a half turn (`rect` is already where that puts them).
    pub fn new(buffers: [(OwnedFd, BufferLayout); 2], rect: Rect, turned: bool) -> Result<Self> {
        let murrine = MurrineDisplay::open(buffers.each_ref().map(|(dma_buf, layout)| (dma_buf.as_fd(), *layout)), rect)?;
        let screen = Screen::new((rect.w, rect.h));
        Ok(Self { murrine: Some(murrine), screen, cpu_at_report: None, turned, times: GpuTimes::default() })
    }

    /// Puts a widget's new look on `layer`, `at` a place in the widget area.
    pub fn put(&mut self, layer: u32, at: Rect, look: Drawn) -> Result<()> {
        self.screen.put(layer, at, look)
    }

    pub fn remove(&mut self, layer: u32) {
        self.screen.remove(layer);
    }

    /// Brings key layer buffer `index` up to date: only what changed since it was last drawn is drawn
    /// again. With `fenced`, hands back a fence for the display to wait on; otherwise waits for the GPU
    /// itself, so the buffer is whole before it's shown.
    pub fn draw(&mut self, index: usize, fenced: bool) -> Result<Done> {
        let started = Instant::now();
        let cpu_started = thread_cpu_time();
        let stale = self.screen.take_stale(index)?;
        if stale.is_empty() {
            return Ok(Done::Now);
        }
        let unused = self.screen.take_unused();
        let murrine = self.murrine.take().context("drawing the widgets failed before")?;
        let (murrine, done) = redraw_murrine(murrine, index, &self.screen.scenes(), &stale, &unused, self.turned, fenced).context("Murrine drawing the widgets")?;
        self.murrine = Some(murrine);
        let drawn = started.elapsed();
        self.record(started.elapsed(), drawn, thread_cpu_time().saturating_sub(cpu_started));
        Ok(done)
    }

    /// Waits for what Murrine last drew, if it hasn't been checked, and checks that it worked.
    pub fn check(&mut self) -> Result<()> {
        let Some(murrine) = self.murrine.take_if(|murrine| murrine.is_unchecked()) else {
            return Ok(());
        };
        let started = Instant::now();
        let finished = murrine.finish().context("Murrine's last redraw of the widgets")?;
        let took = started.elapsed();
        self.times.checking += took;
        self.times.worst_check = self.times.worst_check.max(took);
        self.murrine = Some(finished);
        Ok(())
    }

    fn record(&mut self, took: Duration, drawing: Duration, cpu: Duration) {
        let now = Instant::now();
        let times = &mut self.times;
        let since = *times.since.get_or_insert(now);
        times.frames += 1;
        times.total += took;
        times.drawing += drawing;
        times.cpu += cpu;
        times.worst = times.worst.max(took);
        let window = now.saturating_duration_since(since);
        if window >= REPORT_EVERY {
            let n = f64::from(times.frames);
            let cpu = process_cpu_time();
            let share = match (cpu, self.cpu_at_report) {
                (Some(now_cpu), Some(before)) => format!("{:.1}%", 100.0 * (now_cpu.saturating_sub(before)).as_secs_f64() / window.as_secs_f64()),
                _ => "?".into(),
            };
            self.cpu_at_report = cpu;
            println!(
                "widgets on the GPU with Murrine: {:.1} frames/s, {:.2} ms each ({:.2} ms of it drawing, {:.2} ms running), worst {:.2} ms; receiver {share} of a core; GPU {}",
                n / window.as_secs_f64(),
                times.total.as_secs_f64() * 1000.0 / n,
                times.drawing.as_secs_f64() * 1000.0 / n,
                times.cpu.as_secs_f64() * 1000.0 / n,
                times.worst.as_secs_f64() * 1000.0,
                gpu_clock()
            );
            println!(
                "widgets on the GPU, per frame: {:.2} ms checking it worked, worst {:.2} ms",
                times.checking.as_secs_f64() * 1000.0 / n,
                times.worst_check.as_secs_f64() * 1000.0
            );
            *times = GpuTimes { since: Some(now), ..GpuTimes::default() };
        }
    }
}

/// Gives Murrine back only if it worked.
fn redraw_murrine(
    murrine: &'static mut MurrineDisplay,
    index: usize,
    scenes: &[Scene],
    stale: &[Rect],
    unused: &[u64],
    turned: bool,
    fenced: bool,
) -> Result<(&'static mut MurrineDisplay, Done)> {
    let (murrine, fence) = murrine.redraw(index, scenes, stale, unused, turned)?;
    if fenced {
        return Ok((murrine, Done::After(fence.into())));
    }
    fence.wait(FENCE_WAIT)?;
    Ok((murrine, Done::Now))
}

/// The GPU's clock and load from its devfreq governor, as `devfreq` reports them, if it does.
fn gpu_clock() -> String {
    let Ok(entries) = std::fs::read_dir("/sys/class/devfreq") else { return "clock unknown".into() };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.file_name().is_some_and(|n| n.to_string_lossy().contains("gpu")) {
            continue;
        }
        let read = |name: &str| std::fs::read_to_string(path.join(name)).map(|s| s.trim().to_owned()).unwrap_or_default();
        return format!("at {} Hz (of {}), load {}, governor {}", read("cur_freq"), read("available_frequencies"), read("load"), read("governor"));
    }
    "clock unknown".into()
}

/// The whole receiver's CPU time so far, user and system, from /proc/self/stat.
fn process_cpu_time() -> Option<Duration> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let ticks: u64 = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    let per_second = rustix::param::clock_ticks_per_second();
    Some(Duration::from_secs_f64(ticks as f64 / per_second as f64))
}

/// What this thread has run so far, not counting time it waited.
fn thread_cpu_time() -> Duration {
    let at = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(at.tv_sec as u64, at.tv_nsec as u32)
}
