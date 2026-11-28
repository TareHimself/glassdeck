//! Widget scenes drawn on the GPU: each shape is one quad whose fragment shader works out how much of
//! each pixel it covers, so edges are smooth without multisampling. Shapes go out in batches, one
//! buffer and one draw call each, broken only where a shape needs a different texture. Bitmaps (text
//! lines, images) are uploaded once per key and kept while scenes use them.

use std::collections::HashMap;

use anyhow::{Result, anyhow, ensure};
use glassdeck_widget::{Bitmap, Color, Shape};
use glow::HasContext;

/// Frames a bitmap may go unused before its texture is let go.
const KEEP_UNUSED_FRAMES: u64 = 120;
/// Past the drawn edge, for the edge's smoothing.
const FRINGE: f32 = 1.0;
/// Floats per vertex: position 2, kind 1, then the four parameter vectors.
const VERTEX_FLOATS: usize = 19;

const VERTEX: &str = r"#version 300 es
uniform vec2 area;
uniform bool turned;
layout(location = 0) in vec2 position;
layout(location = 1) in float shape_kind;
layout(location = 2) in vec4 shape_a;
layout(location = 3) in vec4 shape_b;
layout(location = 4) in vec4 shape_first;
layout(location = 5) in vec4 shape_second;
out vec2 p;
flat out int kind;
flat out vec4 a;
flat out vec4 b;
flat out vec4 first;
flat out vec4 second;
void main() {
    p = position;
    kind = int(shape_kind + 0.5);
    a = shape_a;
    b = shape_b;
    first = shape_first;
    second = shape_second;
    vec2 screen = turned ? area - position : position;
    gl_Position = vec4(screen / area * 2.0 - 1.0, 0.0, 1.0);
}
";

const FRAGMENT: &str = r"#version 300 es
precision highp float;
precision highp int;
uniform sampler2D image;
uniform highp sampler2D points;
in vec2 p;
flat in int kind;
flat in vec4 a;
flat in vec4 b;
flat in vec4 first;
flat in vec4 second;
out vec4 color;

const int RECT = 0;
const int ARC = 1;
const int GRAPH = 2;
const float TAU = 6.28318530718;

float round_box(vec2 at, vec2 half_size, float radius) {
    vec2 q = abs(at) - half_size + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float coverage(float distance) {
    return clamp(0.5 - distance, 0.0, 1.0);
}

vec4 over(vec4 top, vec4 below) {
    return top + below * (1.0 - top.a);
}

float segment(vec2 at, vec2 from, vec2 to) {
    vec2 along = to - from;
    float t = clamp(dot(at - from, along) / max(dot(along, along), 1e-6), 0.0, 1.0);
    return length(at - from - along * t);
}

void main() {
    if (kind == RECT) {
        // a: centre and half size; b.x: radius, b.y: stroke width; first: fill, second: stroke
        float d = round_box(p - a.xy, a.zw, b.x);
        vec4 fill = first * coverage(d);
        vec4 stroke = b.y > 0.0 ? second * coverage(abs(d) - b.y * 0.5) : vec4(0.0);
        color = over(stroke, fill);
    } else if (kind == ARC) {
        // a: centre, radius, half width; b: start and sweep in radians clockwise from 12 o'clock
        vec2 at = p - a.xy;
        float angle = atan(at.x, -at.y);
        float along = mod(angle - b.x, TAU);
        float d;
        if (b.y >= TAU || along <= b.y) {
            d = abs(length(at) - a.z);
        } else {
            vec2 start = a.z * vec2(sin(b.x), -cos(b.x));
            vec2 end = a.z * vec2(sin(b.x + b.y), -cos(b.x + b.y));
            d = min(length(at - start), length(at - end));
        }
        color = first * coverage(d - a.w);
    } else if (kind == GRAPH) {
        // a: first x, step, point count, half width; b.x: bottom, b.y: 1 with a fill; first: line, second: fill
        int count = int(a.z);
        int i = clamp(int(floor((p.x - a.x) / a.y)), 0, count - 2);
        float d = 1e9;
        for (int k = -1; k <= 1; k++) {
            int s = clamp(i + k, 0, count - 2);
            d = min(d, segment(p, texelFetch(points, ivec2(s, 0), 0).xy, texelFetch(points, ivec2(s + 1, 0), 0).xy));
        }
        vec4 below = vec4(0.0);
        if (b.y > 0.5) {
            vec2 left = texelFetch(points, ivec2(i, 0), 0).xy;
            vec2 right = texelFetch(points, ivec2(i + 1, 0), 0).xy;
            float x = clamp(p.x, left.x, right.x);
            float line_y = mix(left.y, right.y, (x - left.x) / max(right.x - left.x, 1e-6));
            float last_x = a.x + a.y * float(count - 1);
            float inside = coverage(line_y - p.y) * coverage(p.y - b.x) * coverage(a.x - p.x) * coverage(p.x - last_x);
            below = second * inside;
        }
        color = over(first * coverage(d - a.w), below);
    } else {
        // a: where the bitmap goes; b.x: corner radius
        vec2 uv = (p - a.xy) / a.zw;
        float mask = b.x > 0.0 ? coverage(round_box(p - a.xy - a.zw * 0.5, a.zw * 0.5, b.x)) : 1.0;
        color = texture(image, uv) * mask;
    }
}
";

/// A shape's parameters for the shader, and the quad it covers.
struct Draw {
    kind: f32,
    quad: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    first: [f32; 4],
    second: [f32; 4],
}

/// What a shape needs bound to draw, beyond the shader.
enum Needs {
    Nothing,
    /// Its bitmap's texture on unit 0, filtered or not
    Bitmap(glow::Texture, bool),
    /// Its graph's points on unit 1, as x and y pairs
    Points(Vec<f32>),
}

struct Uploaded {
    texture: glow::Texture,
    used: u64,
}

/// Draws scenes into whatever framebuffer and viewport are bound: the viewport is the widget area.
pub struct ShapePainter {
    program: glow::Program,
    vertices: glow::VertexArray,
    buffer: glow::Buffer,
    area: Option<glow::UniformLocation>,
    turned: Option<glow::UniformLocation>,
    bitmaps: HashMap<u64, Uploaded>,
    points: glow::Texture,
    frame: u64,
}

impl ShapePainter {
    pub fn new(gl: &glow::Context) -> Result<Self> {
        // SAFETY: the caller has the context current; every object is checked.
        unsafe {
            let program = link(gl, VERTEX, FRAGMENT)?;
            let at = |name: &str| gl.get_uniform_location(program, name);
            gl.use_program(Some(program));
            gl.uniform_1_i32(at("image").as_ref(), 0);
            gl.uniform_1_i32(at("points").as_ref(), 1);
            let vertices = gl.create_vertex_array().map_err(|e| anyhow!("creating a vertex array: {e}"))?;
            let buffer = gl.create_buffer().map_err(|e| anyhow!("creating a vertex buffer: {e}"))?;
            gl.bind_vertex_array(Some(vertices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            let stride = (VERTEX_FLOATS * 4) as i32;
            let mut offset = 0;
            for (location, floats) in [(0, 2), (1, 1), (2, 4), (3, 4), (4, 4), (5, 4)] {
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_pointer_f32(location, floats, glow::FLOAT, false, stride, offset * 4);
                offset += floats;
            }
            let points = gl.create_texture().map_err(|e| anyhow!("creating the graph texture: {e}"))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(points));
            for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::NEAREST as i32);
            }
            Ok(Self { program, vertices, buffer, area: at("area"), turned: at("turned"), bitmaps: HashMap::new(), points, frame: 0 })
        }
    }

    /// Draws one widget's `shapes`, its own pixels starting at `origin` of the widget area, which is
    /// `area` pixels and the bound viewport. `turned` draws it a half turn round, for a panel mounted
    /// upside down. Shapes blend over what's there, so clear the widget's box first.
    pub fn draw(&mut self, gl: &glow::Context, shapes: &[Shape], origin: (f32, f32), area: (u32, u32), turned: bool) -> Result<()> {
        // Uploads first: one binds its texture, which would change what a waiting batch samples.
        for shape in shapes {
            if let Shape::Bitmap { bitmap, .. } = shape {
                // SAFETY: the caller has the context current.
                unsafe { self.texture_for(gl, bitmap)? };
            }
        }
        // SAFETY: the caller has the context current; every object was made by `new`.
        unsafe {
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.uniform_2_f32(self.area.as_ref(), area.0 as f32, area.1 as f32);
            gl.uniform_1_i32(self.turned.as_ref(), i32::from(turned));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
        let mut batch = Vec::new();
        let mut bound: Option<(glow::Texture, bool)> = None;
        for shape in shapes {
            let Some((draw, needs)) = self.prepare(shape, origin) else { continue };
            let graph = matches!(needs, Needs::Points(_));
            match needs {
                Needs::Nothing => {}
                Needs::Bitmap(texture, smooth) if bound != Some((texture, smooth)) => {
                    flush(gl, &mut batch);
                    // SAFETY: the caller has the context current; the texture was uploaded above.
                    unsafe { bind_bitmap(gl, texture, smooth) };
                    bound = Some((texture, smooth));
                }
                Needs::Bitmap(..) => {}
                Needs::Points(texels) => {
                    flush(gl, &mut batch);
                    // SAFETY: the caller has the context current; the texture was made by `new`.
                    unsafe { upload_points(gl, self.points, &texels) };
                }
            }
            push_quad(&mut batch, &draw);
            // The next graph would replace these points before this one is drawn
            if graph {
                flush(gl, &mut batch);
            }
        }
        flush(gl, &mut batch);
        // SAFETY: the caller has the context current.
        unsafe { gl.disable(glow::BLEND) };
        Ok(())
    }

    /// Lets go of bitmaps no scene has used for a while; call once per frame.
    pub fn end_frame(&mut self, gl: &glow::Context) {
        self.frame += 1;
        let frame = self.frame;
        self.bitmaps.retain(|_, uploaded| {
            let keep = frame - uploaded.used <= KEEP_UNUSED_FRAMES;
            if !keep {
                // SAFETY: the caller has the context current; the texture is ours and unused from now.
                unsafe { gl.delete_texture(uploaded.texture) };
            }
            keep
        });
    }

    /// The shader's parameters for `shape` and what it needs bound; `None` when it covers nothing.
    fn prepare(&self, shape: &Shape, (ox, oy): (f32, f32)) -> Option<(Draw, Needs)> {
        let none = [0.0; 4];
        Some(match shape {
            Shape::Rect { area, fill, stroke, radius } => {
                let width = stroke.map_or(0.0, |(_, w)| w);
                let grow = width / 2.0 + FRINGE;
                let (x, y) = (ox + area.x, oy + area.y);
                let draw = Draw {
                    kind: 0.0,
                    quad: [x - grow, y - grow, area.w + 2.0 * grow, area.h + 2.0 * grow],
                    a: [x + area.w / 2.0, y + area.h / 2.0, area.w / 2.0, area.h / 2.0],
                    b: [*radius, width, 0.0, 0.0],
                    first: fill.map_or(none, premultiplied),
                    second: stroke.map_or(none, |(color, _)| premultiplied(color)),
                };
                (draw, Needs::Nothing)
            }
            Shape::Arc { cx, cy, r, from, to, width, color } => {
                let (start, end) = if to >= from { (*from, *to) } else { (*to, *from) };
                let reach = r + width / 2.0 + FRINGE;
                let (x, y) = (ox + cx, oy + cy);
                let draw = Draw {
                    kind: 1.0,
                    quad: [x - reach, y - reach, 2.0 * reach, 2.0 * reach],
                    a: [x, y, *r, width / 2.0],
                    b: [start.to_radians(), (end - start).to_radians(), 0.0, 0.0],
                    first: premultiplied(*color),
                    second: none,
                };
                (draw, Needs::Nothing)
            }
            Shape::Graph { points, bottom, width, color, fill } => {
                let (Some(first), Some(second), Some(last)) = (points.first(), points.get(1), points.last()) else { return None };
                let texels: Vec<f32> = points.iter().flat_map(|(x, y)| [ox + x, oy + y]).collect();
                let top = points.iter().map(|(_, y)| *y).fold(f32::INFINITY, f32::min);
                let grow = width / 2.0 + FRINGE;
                let left = ox + first.0;
                let draw = Draw {
                    kind: 2.0,
                    quad: [left - grow, oy + top - grow, last.0 - first.0 + 2.0 * grow, bottom.max(top) - top + 2.0 * grow],
                    a: [left, second.0 - first.0, points.len() as f32, width / 2.0],
                    b: [oy + bottom, if fill.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0],
                    first: premultiplied(*color),
                    second: fill.map_or(none, premultiplied),
                };
                (draw, Needs::Points(texels))
            }
            Shape::Bitmap { bitmap, area, radius, smooth, clip } => {
                let (x, y) = (ox + area.x, oy + area.y);
                let (mut left, mut right) = (x, x + area.w);
                if let Some((from, to)) = clip {
                    left = left.max(ox + from);
                    right = right.min(ox + to);
                }
                if right <= left || area.h <= 0.0 {
                    return None;
                }
                let texture = self.bitmaps.get(&bitmap.key)?.texture;
                let draw = Draw { kind: 3.0, quad: [left, y, right - left, area.h], a: [x, y, area.w, area.h], b: [*radius, 0.0, 0.0, 0.0], first: none, second: none };
                (draw, Needs::Bitmap(texture, *smooth))
            }
        })
    }

    /// The bitmap's texture, uploading it the first time its key is seen.
    unsafe fn texture_for(&mut self, gl: &glow::Context, bitmap: &Bitmap) -> Result<glow::Texture> {
        let frame = self.frame;
        if let Some(uploaded) = self.bitmaps.get_mut(&bitmap.key) {
            uploaded.used = frame;
            return Ok(uploaded.texture);
        }
        ensure!(bitmap.rgba.len() == (bitmap.width * bitmap.height * 4) as usize, "a bitmap's pixels don't match its size");
        // SAFETY: the caller has the context current; the texture is checked.
        unsafe {
            let texture = gl.create_texture().map_err(|e| anyhow!("creating a bitmap texture: {e}"))?;
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                bitmap.width as i32,
                bitmap.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&bitmap.rgba)),
            );
            for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
            }
            self.bitmaps.insert(bitmap.key, Uploaded { texture, used: frame });
            Ok(texture)
        }
    }
}

/// Two triangles covering `draw`'s quad, each vertex carrying the shape's parameters.
fn push_quad(batch: &mut Vec<f32>, draw: &Draw) {
    let [x, y, w, h] = draw.quad;
    for (cx, cy) in [(x, y), (x + w, y), (x, y + h), (x, y + h), (x + w, y), (x + w, y + h)] {
        batch.extend_from_slice(&[cx, cy, draw.kind]);
        for vector in [draw.a, draw.b, draw.first, draw.second] {
            batch.extend_from_slice(&vector);
        }
    }
}

/// Draws what's batched in one call, and empties it.
fn flush(gl: &glow::Context, batch: &mut Vec<f32>) {
    if batch.is_empty() {
        return;
    }
    // SAFETY: the caller has the painter's buffer and vertex array bound and the context current.
    unsafe {
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of(batch), glow::STREAM_DRAW);
        gl.draw_arrays(glow::TRIANGLES, 0, (batch.len() / VERTEX_FLOATS) as i32);
    }
    batch.clear();
}

unsafe fn bind_bitmap(gl: &glow::Context, texture: glow::Texture, smooth: bool) {
    // SAFETY: the caller has the context current and the texture live.
    unsafe {
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        let filter = if smooth { glow::LINEAR } else { glow::NEAREST } as i32;
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
    }
}

unsafe fn upload_points(gl: &glow::Context, points: glow::Texture, texels: &[f32]) {
    // SAFETY: the caller has the context current and the texture live.
    unsafe {
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(points));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RG32F as i32,
            (texels.len() / 2) as i32,
            1,
            0,
            glow::RG,
            glow::FLOAT,
            glow::PixelUnpackData::Slice(Some(bytes_of(texels))),
        );
        gl.active_texture(glow::TEXTURE0);
    }
}

fn premultiplied(color: Color) -> [f32; 4] {
    let a = f32::from(color.a) / 255.0;
    [f32::from(color.r) / 255.0 * a, f32::from(color.g) / 255.0 * a, f32::from(color.b) / 255.0 * a, a]
}

fn bytes_of(floats: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and any byte is a valid u8; the slice covers exactly the floats.
    unsafe { std::slice::from_raw_parts(floats.as_ptr().cast(), std::mem::size_of_val(floats)) }
}

/// Compiles and links a program from GLSL ES 3.00 sources.
pub(crate) unsafe fn link(gl: &glow::Context, vertex: &str, fragment: &str) -> Result<glow::Program> {
    // SAFETY: the caller has the context current; each object is checked.
    unsafe {
        let program = gl.create_program().map_err(|e| anyhow!("creating a program: {e}"))?;
        let mut shaders = Vec::new();
        for (kind, source) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
            let shader = gl.create_shader(kind).map_err(|e| anyhow!("creating a shader: {e}"))?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            ensure!(gl.get_shader_compile_status(shader), "a widget shader doesn't compile: {}", gl.get_shader_info_log(shader));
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

#[cfg(all(test, windows))]
mod tests {
    use glassdeck_widget::{Align, Area, Color, Command, load_font, rasterised_and_scene};

    use super::*;
    use crate::offscreen::Offscreen;

    const SIZE: (u32, u32) = (320, 160);

    fn color(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }

    /// One of each command, including translucent ones and strokes, where the two drawings could differ.
    fn commands() -> Vec<Command> {
        vec![
            Command::Rect { area: Area { x: 8.0, y: 8.0, w: 140.0, h: 60.0 }, fill: Some(color(40, 90, 200, 255)), stroke: Some((color(255, 255, 255, 200), 2.0)), radius: 12.0 },
            Command::Rect { area: Area { x: 20.5, y: 80.0, w: 90.0, h: 30.0 }, fill: Some(color(250, 60, 60, 128)), stroke: None, radius: 0.0 },
            Command::Bar { fraction: 0.6, area: Area { x: 8.0, y: 130.0, w: 200.0, h: 12.0 }, color: color(80, 220, 120, 255) },
            Command::Graph {
                values: (0..30).map(|i| ((i as f32) * 0.5).sin()).collect(),
                area: Area { x: 160.0, y: 10.0, w: 150.0, h: 60.0 },
                color: color(255, 200, 40, 255),
                fill: Some(color(255, 200, 40, 70)),
                min: None,
                max: None,
            },
            Command::Arc { cx: 240.0, cy: 115.0, r: 30.0, from: -120.0, to: 150.0, width: 6.0, color: color(120, 200, 255, 255) },
            Command::Text { text: "Glassdeck 12:34".into(), x: 12.0, y: 20.0, size: 22.0, color: Color::WHITE, align: Align::Left, fit: None, font: None },
        ]
    }

    fn gpu_drawing(shapes: &[Shape], turned: bool) -> Vec<u32> {
        let offscreen = Offscreen::new(SIZE).unwrap();
        let gl = &offscreen.gl;
        let mut painter = ShapePainter::new(gl).unwrap();
        // SAFETY: the offscreen context is current on this thread.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(offscreen.framebuffer()));
            gl.viewport(0, 0, SIZE.0 as i32, SIZE.1 as i32);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        painter.draw(gl, shapes, (0.0, 0.0), SIZE, turned).unwrap();
        offscreen.read_rgb()
    }

    /// How far apart two 0RGB pictures are: the mean channel difference, and the share of pixels
    /// differing by more than an edge's smoothing could.
    fn difference(cpu: &[u32], gpu: &[u32]) -> (f64, f64) {
        let channels = |p: u32| [(p >> 16) as u8, (p >> 8) as u8, p as u8];
        let mut total = 0u64;
        let mut far = 0usize;
        for (&c, &g) in cpu.iter().zip(gpu) {
            let worst = channels(c).iter().zip(channels(g)).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
            total += channels(c).iter().zip(channels(g)).map(|(a, b)| u64::from(a.abs_diff(b))).sum::<u64>();
            if worst > 48 {
                far += 1;
            }
        }
        (total as f64 / (cpu.len() * 3) as f64, far as f64 / cpu.len() as f64)
    }

    #[test]
    fn the_gpu_draws_what_the_rasteriser_draws() {
        let font = load_font(None).unwrap();
        let (argb, shapes) = rasterised_and_scene(&commands(), SIZE, &font).unwrap();
        // The rasteriser's premultiplied ARGB is the picture over black, as the cleared framebuffer is.
        let cpu: Vec<u32> = argb.iter().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, false);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    #[test]
    fn a_turned_panel_gets_the_same_drawing_a_half_turn_round() {
        let font = load_font(None).unwrap();
        let (argb, shapes) = rasterised_and_scene(&commands(), SIZE, &font).unwrap();
        let cpu: Vec<u32> = argb.iter().rev().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, true);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }
}
