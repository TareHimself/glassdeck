//! The widget area, drawn by the GPU straight into the key layer's buffers: what changed is cleared, and
//! every widget that touches it is drawn again. The labels around the area stay as the CPU wrote them.

use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use glassdeck_gpu::gpu::{Gpu, Target};
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_gpu::widgets::ShapePainter;
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_widget::Drawn;
use glow::HasContext;

/// How often the time the GPU spends on widgets is logged.
const REPORT_EVERY: Duration = Duration::from_secs(10);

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
    since: Option<Instant>,
}

pub struct WidgetPainter {
    gpu: Gpu,
    targets: [Target; 2],
    shapes: ShapePainter,
    screen: Screen,
    /// The receiver's CPU time when the GPU times were last reported, to report its share of a core
    cpu_at_report: Option<Duration>,
    /// Where the widget area is in a key layer buffer
    rect: Rect,
    turned: bool,
    times: GpuTimes,
}

impl WidgetPainter {
    /// Draws into the two key layer `buffers` at `rect`; `turned`: the panel is mounted upside down, so
    /// the widgets are drawn turned a half turn (`rect` is already where that puts them).
    pub fn new(buffers: [(OwnedFd, BufferLayout); 2], rect: Rect, turned: bool) -> Result<Self> {
        let gpu = Gpu::open().context("opening the GPU for widgets")?;
        let [first, second] = buffers;
        let targets = [gpu.import(first.0, first.1)?, gpu.import(second.0, second.1)?];
        let shapes = ShapePainter::new(&gpu.gl)?;
        let screen = Screen::new((rect.w, rect.h));
        Ok(Self { gpu, targets, shapes, screen, cpu_at_report: None, rect, turned, times: GpuTimes::default() })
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
        self.shapes.forget(&self.gpu.gl, &self.screen.take_unused());
        let framebuffer = Some(self.targets[index].framebuffer);
        self.shapes.redraw(&self.gpu.gl, &self.screen.scenes(), &stale, framebuffer, self.rect, self.turned)?;
        let drawn = started.elapsed();
        let fence = if fenced { self.gpu.fence()? } else { None };
        let done = match fence {
            Some(fence) => Done::After(fence),
            None => {
                // SAFETY: the context is current.
                unsafe { self.gpu.gl.finish() };
                Done::Now
            }
        };
        self.record(started.elapsed(), drawn, thread_cpu_time().saturating_sub(cpu_started));
        Ok(done)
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
                "widgets on the GPU: {:.1} frames/s, {:.2} ms each ({:.2} ms of it drawing, {:.2} ms running), worst {:.2} ms; receiver {share} of a core; GPU {}",
                n / window.as_secs_f64(),
                times.total.as_secs_f64() * 1000.0 / n,
                times.drawing.as_secs_f64() * 1000.0 / n,
                times.cpu.as_secs_f64() * 1000.0 / n,
                times.worst.as_secs_f64() * 1000.0,
                gpu_clock()
            );
            let c = self.shapes.take_counts();
            println!(
                "widgets on the GPU, per frame: {:.1} batches ({:.2} ms), {:.1} uploads, {:.1} groups ({:.2} ms)",
                f64::from(c.batches) / n,
                c.batch_time.as_secs_f64() * 1000.0 / n,
                f64::from(c.uploads) / n,
                f64::from(c.groups) / n,
                c.group_time.as_secs_f64() * 1000.0 / n
            );
            *times = GpuTimes { since: Some(now), ..GpuTimes::default() };
        }
    }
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
