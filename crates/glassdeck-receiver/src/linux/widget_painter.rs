//! The widget area, drawn by the GPU straight into the key layer's buffers: what changed is cleared, and
//! every widget that touches it is drawn again. The labels around the area stay as the CPU wrote them.

use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use glassdeck_gpu::gpu::{Gpu, Target};
use glassdeck_gpu::widgets::murrine_display::{MurrineDisplay, Stopped};
use glassdeck_gpu::widgets::plan::Scene;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use glassdeck_gpu::widgets::ShapePainter;
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_widget::Drawn;
use glow::HasContext;

use crate::gpu_driver::{GpuDriver, InUse};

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

/// ARM's driver
struct GlDisplay {
    gpu: Gpu,
    targets: [Target; 2],
    shapes: ShapePainter,
}

impl GlDisplay {
    fn open([first, second]: &[(OwnedFd, BufferLayout); 2]) -> Result<Self> {
        let gpu = Gpu::open().context("opening the GPU for widgets")?;
        let import = |(dma_buf, layout): &(OwnedFd, BufferLayout)| gpu.import(dma_buf.try_clone()?, *layout);
        let targets = [import(first)?, import(second)?];
        let shapes = ShapePainter::new(&gpu.gl)?;
        Ok(Self { gpu, targets, shapes })
    }

    fn redraw(&mut self, index: usize, scenes: &[Scene], parts: &[Rect], unused: &[u64], at: Rect, turned: bool) -> Result<()> {
        let gl = &self.gpu.gl;
        self.shapes.forget(gl, unused);
        self.shapes.redraw(gl, scenes, parts, Some(self.targets[index].framebuffer), at, turned)
    }

    /// For what's been drawn so far. Without one, or if it isn't wanted, waits for the GPU instead.
    fn done(&self, fenced: bool) -> Result<Done> {
        let fence = if fenced { self.gpu.fence()? } else { None };
        Ok(match fence {
            Some(fence) => Done::After(fence),
            None => {
                // SAFETY: the context is current.
                unsafe { self.gpu.gl.finish() };
                Done::Now
            }
        })
    }
}

enum Driver {
    Gl(GlDisplay),
    Murrine(&'static mut MurrineDisplay),
}

pub struct WidgetPainter {
    /// Kept so ARM's driver can take over
    buffers: [(OwnedFd, BufferLayout); 2],
    /// `None` only while it draws, or once no driver can
    driver: Option<Driver>,
    /// What it started with, to report if it's Murrine and fails
    started_with: InUse,
    screen: Screen,
    /// The receiver's CPU time when the GPU times were last reported, to report its share of a core
    cpu_at_report: Option<Duration>,
    /// Where the widget area is in a key layer buffer
    rect: Rect,
    turned: bool,
    times: GpuTimes,
    /// Murrine failed since `take_failed_over` was last asked
    failed_over: bool,
}

impl WidgetPainter {
    /// Draws into the two key layer `buffers` at `rect`; `turned`: the panel is mounted upside down, so
    /// the widgets are drawn turned a half turn (`rect` is already where that puts them). ARM's driver
    /// takes over if `started_with` is Murrine and it can't start, or fails later.
    pub fn new(buffers: [(OwnedFd, BufferLayout); 2], rect: Rect, turned: bool, started_with: InUse) -> Result<Self> {
        let murrine = match started_with.driver() {
            GpuDriver::Arms => None,
            GpuDriver::Murrine => {
                let opened = MurrineDisplay::open(buffers.each_ref().map(|(dma_buf, layout)| (dma_buf.as_fd(), *layout)), rect);
                opened.inspect_err(|e| started_with.failed(&format!("it can't start drawing the widgets: {e:#}"))).ok()
            }
        };
        let driver = match murrine {
            Some(murrine) => Driver::Murrine(murrine),
            None => Driver::Gl(GlDisplay::open(&buffers)?),
        };
        let screen = Screen::new((rect.w, rect.h));
        Ok(Self { buffers, driver: Some(driver), started_with, screen, cpu_at_report: None, rect, turned, times: GpuTimes::default(), failed_over: false })
    }

    pub fn driver(&self) -> &'static str {
        match &self.driver {
            Some(Driver::Gl(_)) => "ARM's driver",
            Some(Driver::Murrine(_)) => "Murrine",
            None => "no driver",
        }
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
    /// itself, so the buffer is whole before it's shown. If Murrine fails, it draws nothing, and
    /// `take_failed_over` says so.
    pub fn draw(&mut self, index: usize, fenced: bool) -> Result<Done> {
        let started = Instant::now();
        let cpu_started = thread_cpu_time();
        let stale = self.screen.take_stale(index)?;
        if stale.is_empty() {
            return Ok(Done::Now);
        }
        let unused = self.screen.take_unused();
        let (done, drawn) = match self.driver.take().context("no driver can draw the widgets")? {
            Driver::Murrine(murrine) => match redraw_murrine(murrine, index, &self.screen.scenes(), &stale, &unused, self.turned, fenced) {
                Ok((murrine, done)) => {
                    self.driver = Some(Driver::Murrine(murrine));
                    (done, started.elapsed())
                }
                Err(stopped) => {
                    self.murrine_failed(stopped)?;
                    return Ok(Done::Now);
                }
            },
            Driver::Gl(mut gl) => {
                gl.redraw(index, &self.screen.scenes(), &stale, &unused, self.rect, self.turned)?;
                let drawn = started.elapsed();
                let done = gl.done(fenced)?;
                self.driver = Some(Driver::Gl(gl));
                (done, drawn)
            }
        };
        self.record(started.elapsed(), drawn, thread_cpu_time().saturating_sub(cpu_started));
        Ok(done)
    }

    /// Waits for what Murrine last drew, if it hasn't been checked, and checks that it worked. If it
    /// didn't, ARM's driver takes over, and `take_failed_over` says so.
    pub fn check(&mut self) -> Result<()> {
        let unchecked = |driver: &mut Driver| matches!(driver, Driver::Murrine(murrine) if murrine.is_unchecked());
        let Some(Driver::Murrine(murrine)) = self.driver.take_if(unchecked) else {
            return Ok(());
        };
        let started = Instant::now();
        let finished = murrine.finish();
        let took = started.elapsed();
        self.times.checking += took;
        self.times.worst_check = self.times.worst_check.max(took);
        match finished {
            Ok(murrine) => self.driver = Some(Driver::Murrine(murrine)),
            Err(stopped) => self.murrine_failed(stopped)?,
        }
        Ok(())
    }

    /// Whether Murrine failed since the last call. A failed job could have written anywhere in the key
    /// layer's buffers, labels included, so the caller writes those again, then draws again.
    pub fn take_failed_over(&mut self) -> bool {
        std::mem::take(&mut self.failed_over)
    }

    /// Draws every widget again in each buffer before it's next shown.
    pub fn spoil_all(&mut self) {
        self.screen.spoil_all();
    }

    /// ARM's driver takes over, once none of Murrine's jobs can still be drawing into the buffers.
    /// Neither buffer's widgets can be trusted, so each buffer's are all drawn again before it's next shown.
    fn murrine_failed(&mut self, mut stopped: Stopped) -> Result<()> {
        self.started_with.failed(&format!("drawing the widgets: {:#}", stopped.why));
        if let Err(e) = stopped.wait_until_idle() {
            eprintln!("error: Murrine's jobs may still be drawing into the key layer, which ARM's driver draws into now: {e:#}");
        }
        self.driver = Some(Driver::Gl(GlDisplay::open(&self.buffers)?));
        self.screen.spoil_all();
        self.failed_over = true;
        Ok(())
    }

    fn record(&mut self, took: Duration, drawing: Duration, cpu: Duration) {
        let now = Instant::now();
        let driver = self.driver();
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
                "widgets on the GPU with {}: {:.1} frames/s, {:.2} ms each ({:.2} ms of it drawing, {:.2} ms running), worst {:.2} ms; receiver {share} of a core; GPU {}",
                driver,
                n / window.as_secs_f64(),
                times.total.as_secs_f64() * 1000.0 / n,
                times.drawing.as_secs_f64() * 1000.0 / n,
                times.cpu.as_secs_f64() * 1000.0 / n,
                times.worst.as_secs_f64() * 1000.0,
                gpu_clock()
            );
            match &mut self.driver {
                Some(Driver::Gl(gl)) => {
                    let c = gl.shapes.take_counts();
                    println!(
                        "widgets on the GPU, per frame: {:.1} batches ({:.2} ms), {:.1} uploads, {:.1} groups ({:.2} ms)",
                        f64::from(c.batches) / n,
                        c.batch_time.as_secs_f64() * 1000.0 / n,
                        f64::from(c.uploads) / n,
                        f64::from(c.groups) / n,
                        c.group_time.as_secs_f64() * 1000.0 / n
                    );
                }
                Some(Driver::Murrine(_)) => println!(
                    "widgets on the GPU, per frame: {:.2} ms checking it worked, worst {:.2} ms",
                    times.checking.as_secs_f64() * 1000.0 / n,
                    times.worst_check.as_secs_f64() * 1000.0
                ),
                None => {}
            }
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
) -> Result<(&'static mut MurrineDisplay, Done), Stopped> {
    let (murrine, fence) = murrine.redraw(index, scenes, stale, unused, turned)?;
    if fenced {
        return Ok((murrine, Done::After(fence.into())));
    }
    match fence.wait(FENCE_WAIT) {
        Ok(()) => Ok((murrine, Done::Now)),
        Err(e) => Err(murrine.stop(e)),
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
