//! The widget area, drawn by the GPU straight into the key layer's buffers. Each widget's latest scene
//! is drawn in its box; pixel tiles (install progress, a widget's error) go into a texture the size of
//! the area that's copied first. The labels around the area stay as the CPU wrote them.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_gpu::gpu::{Gpu, Target};
use glassdeck_gpu::widgets::{ShapePainter, Target as ShapeTarget};
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_widget::{Drawn, Shape};
use glow::HasContext;

/// How often the time the GPU spends on widgets is logged.
const REPORT_EVERY: Duration = Duration::from_secs(10);

const VERTEX: &str = r"#version 300 es
uniform bool turned;
out vec2 uv;
void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    uv = turned ? 1.0 - corner : corner;
    gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
";

// Tiles are premultiplied ARGB words; little-endian, their bytes read as B, G, R, A.
const FRAGMENT: &str = r"#version 300 es
precision mediump float;
uniform sampler2D tiles;
in vec2 uv;
out vec4 color;
void main() {
    color = texture(tiles, uv).bgra;
}
";

/// Where the widget area is in a key layer buffer, in pixels from its top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// What the display must wait for before it shows a buffer the painter drew into.
pub enum Done {
    Now,
    /// The GPU is still drawing; this fence signals when it's done
    After(OwnedFd),
}

/// A box in the widget area, in the area's own pixels.
type Box = (u32, u32, u32, u32);

fn overlaps(a: Box, b: Box) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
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
    texture: glow::Texture,
    copy: glow::Program,
    vertices: glow::VertexArray,
    shapes: ShapePainter,
    scenes: HashMap<Box, Vec<Shape>>,
    /// Boxes the texture holds pixels for; with none, the texture isn't drawn at all
    pixel_boxes: Vec<Box>,
    /// What each buffer lacks: boxes changed since it was last drawn. Only those are drawn again.
    stale: [Vec<Box>; 2],
    /// The receiver's CPU time when the GPU times were last reported, to report its share of a core
    cpu_at_report: Option<Duration>,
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
        let gl = &gpu.gl;
        let shapes = ShapePainter::new(gl)?;
        // SAFETY: the context is current on this thread, which keeps the painter; every object is checked.
        let (texture, copy, vertices) = unsafe {
            let texture = gl.create_texture().map_err(|e| anyhow!("creating the widget texture: {e}"))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            let clear = vec![0u8; rect.w as usize * rect.h as usize * 4];
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                rect.w as i32,
                rect.h as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&clear)),
            );
            for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::NEAREST as i32);
            }
            for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
            }
            let copy = link(gl)?;
            gl.use_program(Some(copy));
            gl.uniform_1_i32(gl.get_uniform_location(copy, "turned").as_ref(), i32::from(turned));
            gl.uniform_1_i32(gl.get_uniform_location(copy, "tiles").as_ref(), 0);
            let vertices = gl.create_vertex_array().map_err(|e| anyhow!("creating a vertex array: {e}"))?;
            (texture, copy, vertices)
        };
        Ok(Self { gpu, targets, texture, copy, vertices, shapes,
            scenes: HashMap::new(),
            pixel_boxes: Vec::new(),
            stale: [vec![(0, 0, rect.w, rect.h)], vec![(0, 0, rect.w, rect.h)]],
            cpu_at_report: None,
            rect,
            turned,
            times: GpuTimes::default(),
        })
    }

    /// Takes a widget's new look at (`x`, `y`) of the widget area. Pixels replace any scene they cover;
    /// a scene clears the pixels under it.
    pub fn write(&mut self, x: u32, y: u32, w: u32, h: u32, content: Drawn) -> Result<()> {
        ensure!(x + w <= self.rect.w && y + h <= self.rect.h, "a {w}x{h} widget tile at ({x}, {y}) doesn't fit the {}x{} widget area", self.rect.w, self.rect.h);
        let at = (x, y, w, h);
        for stale in &mut self.stale {
            stale.push(at);
        }
        match content {
            Drawn::Pixels(pixels) => {
                ensure!(pixels.len() == (w * h) as usize, "a {w}x{h} widget tile has {} pixels", pixels.len());
                self.scenes.retain(|&other, _| !overlaps(other, at));
                self.upload(at, &pixels.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>());
                if pixels.iter().any(|&p| p != 0) {
                    self.pixel_boxes.push(at);
                } else {
                    self.pixel_boxes.retain(|&other| !overlaps(other, at));
                }
            }
            Drawn::Scene(shapes) => {
                let covered: Vec<Box> = self.pixel_boxes.iter().copied().filter(|&other| overlaps(other, at)).collect();
                for &(px, py, pw, ph) in &covered {
                    self.upload((px, py, pw, ph), &vec![0; (pw * ph * 4) as usize]);
                }
                self.pixel_boxes.retain(|other| !covered.contains(other));
                self.scenes.retain(|&other, _| !overlaps(other, at));
                self.scenes.insert(at, shapes);
            }
        }
        Ok(())
    }

    fn upload(&mut self, (x, y, w, h): Box, bytes: &[u8]) {
        let gl = &self.gpu.gl;
        // SAFETY: the context is current; the texture was made by `new` at the area's size, which `write` checked.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                x as i32,
                y as i32,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(bytes)),
            );
        }
    }

    /// Brings key layer buffer `index` up to date: only the boxes that changed since it was last drawn
    /// are drawn again. With `fenced`, hands back a fence for the display to wait on; otherwise waits
    /// for the GPU itself, so the buffer is whole before it's shown.
    pub fn draw(&mut self, index: usize, fenced: bool) -> Result<Done> {
        let started = Instant::now();
        let cpu_started = thread_cpu_time();
        let mut stale = std::mem::take(self.stale.get_mut(index).context("the key layer has two buffers")?);
        // A widget that redraws every frame changed twice since this buffer was last drawn
        stale.sort_unstable();
        stale.dedup();
        if stale.is_empty() {
            return Ok(Done::Now);
        }
        let target = &self.targets[index];
        let gl = &self.gpu.gl;
        let Rect { x, y, w, h } = self.rect;
        let turned = self.turned;
        // A box of the area as the framebuffer's scissor: its rows run from the top of the screen.
        let scissor = |(bx, by, bw, bh): Box| {
            let (sx, sy) = if turned { (w - bx - bw, h - by - bh) } else { (bx, by) };
            ((x + sx) as i32, (y + sy) as i32, bw as i32, bh as i32)
        };
        // SAFETY: the context is current; every object was made by `new`.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            gl.viewport(x as i32, y as i32, w as i32, h as i32);
            gl.enable(glow::SCISSOR_TEST);
        }
        // Every group layer first, so the key layer's render pass isn't broken by switching to them
        for (&at, shapes) in self.scenes.iter().filter(|&(&at, _)| stale.iter().any(|&dirty| overlaps(at, dirty))) {
            self.shapes.draw_layers(gl, shapes, (at.0 as f32, at.1 as f32), (w, h))?;
        }
        // SAFETY: the context is current; the layers bound their own framebuffers.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            gl.viewport(x as i32, y as i32, w as i32, h as i32);
            gl.enable(glow::SCISSOR_TEST);
        }
        for &dirty in &stale {
            let (sx, sy, sw, sh) = scissor(dirty);
            // SAFETY: the context is current; every object was made by `new`.
            unsafe {
                gl.scissor(sx, sy, sw, sh);
                gl.disable(glow::BLEND);
                if self.pixel_boxes.iter().any(|&p| overlaps(p, dirty)) {
                    gl.use_program(Some(self.copy));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                    gl.bind_vertex_array(Some(self.vertices));
                    gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                } else {
                    gl.clear_color(0.0, 0.0, 0.0, 0.0);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
            }
            for (&at, shapes) in self.scenes.iter().filter(|&(&at, _)| overlaps(at, dirty)) {
                let clip = intersection(at, dirty);
                let (cx, cy, cw, ch) = scissor(clip);
                let into = ShapeTarget {
                    framebuffer: Some(target.framebuffer),
                    viewport: [x as i32, y as i32, w as i32, h as i32],
                    clip: Some([cx, cy, cw, ch]),
                    area: (w, h),
                    turned,
                };
                self.shapes.draw(gl, shapes, (at.0 as f32, at.1 as f32), &into)?;
            }
        }
        self.shapes.end_frame(gl);
        // SAFETY: the context is current.
        unsafe { gl.disable(glow::SCISSOR_TEST) };
        let drawn = started.elapsed();
        let fence = if fenced { self.gpu.fence()? } else { None };
        let done = match fence {
            Some(fence) => Done::After(fence),
            None => {
                // SAFETY: the context is current.
                unsafe { gl.finish() };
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

/// The program that copies the pixel texture onto the area.
unsafe fn link(gl: &glow::Context) -> Result<glow::Program> {
    // SAFETY: the caller has the context current; each object is checked.
    unsafe {
        let program = gl.create_program().map_err(|e| anyhow!("creating a program: {e}"))?;
        let mut shaders = Vec::new();
        for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
            let shader = gl.create_shader(kind).map_err(|e| anyhow!("creating a shader: {e}"))?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            ensure!(gl.get_shader_compile_status(shader), "the widget shader doesn't compile: {}", gl.get_shader_info_log(shader));
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.link_program(program);
        ensure!(gl.get_program_link_status(program), "the widget program doesn't link: {}", gl.get_program_info_log(program));
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        Ok(program)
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

fn intersection(a: Box, b: Box) -> Box {
    let (x, y) = (a.0.max(b.0), a.1.max(b.1));
    let (right, bottom) = ((a.0 + a.2).min(b.0 + b.2), (a.1 + a.3).min(b.1 + b.3));
    (x, y, right.saturating_sub(x), bottom.saturating_sub(y))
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
