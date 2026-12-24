//! Widget scenes drawn on the GPU: each shape is one quad whose fragment shader works out how much of
//! each pixel it covers, so edges are smooth without multisampling. What shapes read is packed into
//! two atlases: text lines, images and gradient ramps in a colour one, curves and graph points in a
//! float one. So shapes go out in a few batches, broken only by group layers or an image too big for
//! the atlas. A frame's vertices go to the GPU in one upload.

use std::collections::HashMap;

use std::sync::Arc;

use anyhow::{Result, anyhow, ensure};
use glassdeck_widget::{Area, Bitmap, BitmapPart, Color, Effect, Filter, Paint, Pixels, RAMP_SAMPLES, Shape, Spread};

use crate::atlas::{Atlas, Texels};
use crate::gpu_shape::{PaintKind, ShapeKind};
use plan::Scene;
use rect::Rect;
use glow::HasContext;

/// Frames a bitmap may go unused before its texture is let go.
const KEEP_UNUSED_FRAMES: u64 = 120;
/// Past the drawn edge, for the edge's smoothing.
const FRINGE: f32 = 1.0;
/// The colour atlas, RGBA8: 4 MB
const COLOUR_ATLAS: (u32, u32) = (1024, 1024);
/// The float atlas, RGBA32F: 4 MB. A shape's data runs along rows of this width.
const DATA_ATLAS: (u32, u32) = (1024, 256);
/// Floats per vertex: position 2, kind 1, the four parameter vectors, the paint's kind and spread,
/// where the vertex is in the shape's own coordinates (the same as its position, except in a turned
/// layer), then where its colour data and its float data are in their atlases.
const VERTEX_FLOATS: usize = 34;

const VERTEX: &str = r"#version 300 es
uniform vec2 area;
uniform bool turned;
layout(location = 0) in vec2 position;
layout(location = 1) in float shape_kind;
layout(location = 2) in vec4 shape_a;
layout(location = 3) in vec4 shape_b;
layout(location = 4) in vec4 shape_first;
layout(location = 5) in vec4 shape_second;
layout(location = 6) in float shape_paint_kind;
layout(location = 7) in vec4 shape_paint;
layout(location = 8) in vec2 shape_local;
layout(location = 9) in vec4 shape_colour_at;
layout(location = 10) in vec4 shape_data_at;
out vec2 p;
flat out vec4 colour_at;
flat out vec4 data_at;
flat out int paint_kind;
flat out vec4 paint;
flat out int kind;
flat out vec4 a;
flat out vec4 b;
flat out vec4 first;
flat out vec4 second;
void main() {
    p = shape_local;
    kind = int(shape_kind + 0.5);
    a = shape_a;
    b = shape_b;
    first = shape_first;
    second = shape_second;
    paint_kind = int(shape_paint_kind + 0.5);
    paint = shape_paint;
    colour_at = shape_colour_at;
    data_at = shape_data_at;
    vec2 screen = turned ? area - position : position;
    gl_Position = vec4(screen / area * 2.0 - 1.0, 0.0, 1.0);
}
";

const FRAGMENT: &str = r"#version 300 es
precision highp float;
precision highp int;
// The colour atlas (or a texture of its own), and the float atlas
uniform sampler2D image;
uniform highp sampler2D data;
in vec2 p;
// Where this shape's colour data is: a picture's corners, or a ramp's first and last samples
flat in vec4 colour_at;
// Where its float data starts, and the width its rows run to
flat in vec4 data_at;
flat in int paint_kind;
flat in vec4 paint;
flat in int kind;
flat in vec4 a;
flat in vec4 b;
flat in vec4 first;
flat in vec4 second;
out vec4 color;

const int RECT = 0;
const int ARC = 1;
const int GRAPH = 2;
const int PATH = 4;
const int SHADOW = 5;
const int LAYER = 6;
const float TAU = 6.28318530718;

// The shape's `i`th texel of float data.
vec4 data_texel(int i) {
    int width = int(data_at.z);
    return texelFetch(data, ivec2(int(data_at.x) + i % width, int(data_at.y) + i / width), 0);
}

// A fill's colour here: `solid`, or the gradient's ramp at this pixel's place along it.
vec4 fill_at(vec4 solid) {
    if (paint_kind == 0) {
        return solid;
    }
    float t;
    if (paint_kind == 1) {
        vec2 along_line = paint.zw - paint.xy;
        t = dot(p - paint.xy, along_line) / max(dot(along_line, along_line), 1e-6);
    } else {
        t = length(p - paint.xy) / max(paint.z, 1e-6);
    }
    return texture(image, mix(colour_at.xy, colour_at.zw, clamp(t, 0.0, 1.0)));
}

// Where a quadratic with coordinates c0, c1, c2 (relative to the pixel) crosses 0, as two t values.
vec2 roots(float c0, float c1, float c2) {
    float a = c0 - 2.0 * c1 + c2;
    float b = c0 - c1;
    if (abs(a) < 1.0 / 65536.0) {
        float t = c0 * 0.5 / b;
        return vec2(t, t);
    }
    float d = sqrt(max(b * b - a * c0, 0.0));
    return vec2((b - d) / a, (b + d) / a);
}

float along(float c0, float c1, float c2, float t) {
    float a = c0 - 2.0 * c1 + c2;
    float b = c0 - c1;
    return (a * t - 2.0 * b) * t + c0;
}

// Which of a curve's roots cross the ray, from which side of it each control point is (Lengyel's Slug).
uint crossing(float c0, float c1, float c2) {
    uint index = (c0 > 0.0 ? 2u : 0u) + (c1 > 0.0 ? 4u : 0u) + (c2 > 0.0 ? 8u : 0u);
    return (0x2E74u >> index) & 3u;
}

float round_box(vec2 at, vec2 half_size, float radius) {
    vec2 q = abs(at) - half_size + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float coverage(float distance) {
    return clamp(0.5 - distance, 0.0, 1.0);
}

// 0 linear, 1 nearest, 2 pixel: nearest, with the edges between texels blended over one screen pixel
vec2 filtered(vec2 q, vec2 texels, vec2 pixels_per_texel, float mode) {
    if (mode < 0.5) {
        return q;
    }
    if (mode < 1.5) {
        return floor(q) + 0.5;
    }
    vec2 edge = floor(q + 0.5);
    return clamp(edge - 0.5 + clamp((q - edge) * pixels_per_texel + 0.5, 0.0, 1.0), vec2(0.5), texels - 0.5);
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
        vec4 fill = fill_at(first) * coverage(d);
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
            d = min(d, segment(p, data_texel(s).xy, data_texel(s + 1).xy));
        }
        vec4 below = vec4(0.0);
        if (b.y > 0.5) {
            vec2 left = data_texel(i).xy;
            vec2 right = data_texel(i + 1).xy;
            float x = clamp(p.x, left.x, right.x);
            float line_y = mix(left.y, right.y, (x - left.x) / max(right.x - left.x, 1e-6));
            float last_x = a.x + a.y * float(count - 1);
            float inside = coverage(line_y - p.y) * coverage(p.y - b.x) * coverage(a.x - p.x) * coverage(p.x - last_x);
            below = second * inside;
        }
        color = over(first * coverage(d - a.w), below);
    } else if (kind == LAYER) {
        // a: the part of the layer drawn, b.x: the group's alpha; the layer is on unit 0
        color = texture(image, mix(colour_at.xy, colour_at.zw, (p - a.xy) / a.zw)) * b.x;
    } else if (kind == SHADOW) {
        // a: centre and half size; b.x: radius, b.y: blur, the pixels the edge fades over; first: colour
        float d = round_box(p - a.xy, a.zw, b.x);
        float t = clamp(0.5 - d / max(b.y, 1e-6), 0.0, 1.0);
        color = first * (b.y > 0.0 ? t * t * (3.0 - 2.0 * t) : coverage(d));
    } else if (kind == PATH) {
        // a.y: how many curves, in the float data; first: the colour.
        // Rays from the pixel toward +x and +y count signed crossings (nonzero winding), each softened
        // by how far into the pixel it lands, and are weighted by how near their nearest crossing is.
        int count = int(a.y);
        float xcov = 0.0;
        float ycov = 0.0;
        float xwgt = 0.0;
        float ywgt = 0.0;
        for (int c = 0; c < count; c++) {
            vec4 head = data_texel(2 * c);
            vec4 tail = data_texel(2 * c + 1);
            vec2 p0 = head.xy - p;
            vec2 p1 = head.zw - p;
            vec2 p2 = tail.xy - p;
            uint across = crossing(p0.y, p1.y, p2.y);
            if (across != 0u) {
                vec2 t = roots(p0.y, p1.y, p2.y);
                float x1 = along(p0.x, p1.x, p2.x, t.x);
                float x2 = along(p0.x, p1.x, p2.x, t.y);
                if ((across & 1u) != 0u) {
                    xcov += clamp(x1 + 0.5, 0.0, 1.0);
                    xwgt = max(xwgt, clamp(1.0 - abs(x1) * 2.0, 0.0, 1.0));
                }
                if (across > 1u) {
                    xcov -= clamp(x2 + 0.5, 0.0, 1.0);
                    xwgt = max(xwgt, clamp(1.0 - abs(x2) * 2.0, 0.0, 1.0));
                }
            }
            across = crossing(p0.x, p1.x, p2.x);
            if (across != 0u) {
                vec2 t = roots(p0.x, p1.x, p2.x);
                float y1 = along(p0.y, p1.y, p2.y, t.x);
                float y2 = along(p0.y, p1.y, p2.y, t.y);
                if ((across & 1u) != 0u) {
                    ycov -= clamp(y1 + 0.5, 0.0, 1.0);
                    ywgt = max(ywgt, clamp(1.0 - abs(y1) * 2.0, 0.0, 1.0));
                }
                if (across > 1u) {
                    ycov += clamp(y2 + 0.5, 0.0, 1.0);
                    ywgt = max(ywgt, clamp(1.0 - abs(y2) * 2.0, 0.0, 1.0));
                }
            }
        }
        float weighted = abs(xcov * xwgt + ycov * ywgt) / max(xwgt + ywgt, 1.0 / 65536.0);
        color = fill_at(first) * clamp(max(weighted, min(abs(xcov), abs(ycov))), 0.0, 1.0);
    } else {
        // a: where the bitmap goes; b.x: corner radius, b.yz: the part's size in texels, b.w: its filter;
        // first: the tint, premultiplied
        vec2 q = filtered((p - a.xy) / a.zw * b.yz, b.yz, a.zw / b.yz, b.w);
        float mask = b.x > 0.0 ? coverage(round_box(p - a.xy - a.zw * 0.5, a.zw * 0.5, b.x)) : 1.0;
        color = texture(image, mix(colour_at.xy, colour_at.zw, q / b.yz)) * first * mask;
    }
}
";

/// A shape's parameters for the shader, and the quad it covers.
struct Draw {
    kind: ShapeKind,
    quad: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    first: [f32; 4],
    second: [f32; 4],
    paint_kind: PaintKind,
    /// A linear gradient's two ends, or a radial one's centre and radius
    paint: [f32; 4],
    /// Where its colour data is, from 0 to 1 across the texture: a picture's corners, or a ramp's
    /// first and last samples (x, y, then x, y)
    colour_at: [f32; 4],
    /// Where its float data starts in the float atlas, and the width its rows run to
    data_at: [f32; 4],
}

/// What a shape reads besides its parameters, placed in the atlases when it's drawn.
#[derive(Default)]
struct Needs {
    bitmap: Option<Arc<Bitmap>>,
    /// Of `bitmap`, if it isn't all drawn
    part: Option<BitmapPart>,
    /// Graph points or path curves, as RGBA float texels
    data: Option<(Data, Vec<f32>)>,
    ramp: Option<Vec<u8>>,
}

/// What's bound on the two units shapes read: the colour atlas (or a texture of its own), and the
/// float atlas (or one of its own). A shape whose textures differ ends the batch before it.
#[derive(Clone, Copy, Default, PartialEq)]
struct Bound {
    image: Option<glow::Texture>,
    data: Option<glow::Texture>,
}

/// The kinds of data a shape brings, which name its content with its bytes.
#[derive(Clone, Copy, Hash)]
enum Data {
    Points,
    Curves,
    Ramp,
    Bitmap,
}

/// The unit uploads bind on, which no draw reads.
const UPLOAD_UNIT: u32 = glow::TEXTURE4;

/// Where a shape's data ended up: in an atlas, or a texture of its own if it didn't fit.
struct Placed {
    texture: glow::Texture,
    /// x, y, width and height in texels, in a texture of `size`
    at: [u32; 4],
    size: (u32, u32),
}

impl Placed {
    fn ramp_ends(&self) -> [f32; 4] {
        ramp_ends(self.at, self.size)
    }
}

/// Where `part` of a bitmap placed `at` (x, y, width and height) is.
fn part_at(at: [u32; 4], part: Option<BitmapPart>) -> [u32; 4] {
    match part {
        None => at,
        Some(BitmapPart { x, y, w, h }) => [at[0] + x, at[1] + y, w, h],
    }
}

/// The corners of `at` (x, y, width and height), from 0 to 1 across a texture of `size`.
fn corners(at: [u32; 4], size: (u32, u32)) -> [f32; 4] {
    let [x, y, w, h] = at.map(|v| v as f32);
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    [x / sw, y / sh, (x + w) / sw, (y + h) / sh]
}

/// The first and last sample centres of a ramp at `at`, from 0 to 1 across a texture of `size`.
fn ramp_ends(at: [u32; 4], size: (u32, u32)) -> [f32; 4] {
    let [x, y, w, _] = at.map(|v| v as f32);
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    let v = (y + 0.5) / sh;
    [(x + 0.5) / sw, v, (x + w - 0.5) / sw, v]
}

fn key_of(kind: Data, bytes: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&(kind, bytes), &mut hasher);
    std::hash::Hasher::finish(&hasher)
}

/// What a bitmap with key `bitmap` is kept by.
fn bitmap_key(bitmap: u64) -> u64 {
    key_of(Data::Bitmap, &bitmap.to_le_bytes())
}

/// A fill's colour for the shader (solid) or its gradient: kind, spread, and the ramp to bind.
fn paint_of(paint: &Paint, area: Area, (ox, oy): (f32, f32)) -> ([f32; 4], PaintKind, [f32; 4], Option<Vec<u8>>) {
    match paint.spread(area) {
        None => {
            let Paint::Solid(color) = paint else { unreachable!("only a solid paint has no spread") };
            (premultiplied(*color), PaintKind::Solid, [0.0; 4], None)
        }
        Some((colors, Spread::Linear { from, to })) => ([0.0; 4], PaintKind::Linear, [ox + from.0, oy + from.1, ox + to.0, oy + to.1], Some(Paint::ramp(colors))),
        Some((colors, Spread::Radial { centre, radius })) => ([0.0; 4], PaintKind::Radial, [ox + centre.0, oy + centre.1, radius, 0.0], Some(Paint::ramp(colors))),
    }
}

fn prepare_rect(area: Area, fill: Option<&Paint>, stroke: Option<(Color, f32)>, radius: f32, origin: (f32, f32)) -> (Draw, Needs) {
    let (ox, oy) = origin;
    let width = stroke.map_or(0.0, |(_, w)| w);
    let grow = width / 2.0 + FRINGE;
    let (x, y) = (ox + area.x, oy + area.y);
    let (first, paint_kind, paint, ramp) = match fill {
        Some(fill) => paint_of(fill, area, origin),
        None => ([0.0; 4], PaintKind::Solid, [0.0; 4], None),
    };
    let draw = Draw {
        kind: ShapeKind::Rect,
        quad: [x - grow, y - grow, area.w + 2.0 * grow, area.h + 2.0 * grow],
        a: [x + area.w / 2.0, y + area.h / 2.0, area.w / 2.0, area.h / 2.0],
        b: [radius, width, 0.0, 0.0],
        first,
        second: stroke.map_or([0.0; 4], |(color, _)| premultiplied(color)),
        paint_kind,
        paint,
        colour_at: [0.0; 4],
        data_at: [0.0; 4],
    };
    (draw, Needs { ramp, ..Needs::default() })
}

/// `None` when there's no line to draw.
fn prepare_graph(points: &[(f32, f32)], bottom: f32, width: f32, color: Color, fill: Option<Color>, (ox, oy): (f32, f32)) -> Option<(Draw, Needs)> {
    let (Some(first), Some(second), Some(last)) = (points.first(), points.get(1), points.last()) else { return None };
    let texels: Vec<f32> = points.iter().flat_map(|(x, y)| [ox + x, oy + y, 0.0, 0.0]).collect();
    let top = points.iter().map(|(_, y)| *y).fold(f32::INFINITY, f32::min);
    let grow = width / 2.0 + FRINGE;
    let left = ox + first.0;
    let draw = Draw {
        kind: ShapeKind::Graph,
        quad: [left - grow, oy + top - grow, last.0 - first.0 + 2.0 * grow, bottom.max(top) - top + 2.0 * grow],
        a: [left, second.0 - first.0, points.len() as f32, width / 2.0],
        b: [oy + bottom, if fill.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0],
        first: premultiplied(color),
        second: fill.map_or([0.0; 4], premultiplied),
        paint_kind: PaintKind::Solid,
        paint: [0.0; 4],
        colour_at: [0.0; 4],
        data_at: [0.0; 4],
    };
    Some((draw, Needs { data: Some((Data::Points, texels)), ..Needs::default() }))
}

fn prepare_path(curves: &[[f32; 6]], bounds: Area, area: Area, paint: &Paint, origin: (f32, f32)) -> (Draw, Needs) {
    let (ox, oy) = origin;
    let texels: Vec<f32> = curves.iter().flat_map(|c| [ox + c[0], oy + c[1], ox + c[2], oy + c[3], ox + c[4], oy + c[5], 0.0, 0.0]).collect();
    let (first, paint_kind, spread, ramp) = paint_of(paint, area, origin);
    let draw = Draw {
        kind: ShapeKind::Path,
        quad: [ox + bounds.x - FRINGE, oy + bounds.y - FRINGE, bounds.w + 2.0 * FRINGE, bounds.h + 2.0 * FRINGE],
        a: [0.0, curves.len() as f32, 0.0, 0.0],
        b: [0.0; 4],
        first,
        second: [0.0; 4],
        paint_kind,
        paint: spread,
        colour_at: [0.0; 4],
        data_at: [0.0; 4],
    };
    (draw, Needs { data: Some((Data::Curves, texels)), ramp, ..Needs::default() })
}

struct Uploaded {
    texture: glow::Texture,
    used: u64,
}

/// Where a scene is drawn: a framebuffer, the viewport the widgets are drawn in, what of it may
/// be drawn on, the viewport's size in pixels, and whether it's drawn a half turn round for a panel
/// mounted upside down.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub framebuffer: Option<glow::Framebuffer>,
    /// x, y, width and height, in the framebuffer's pixels
    pub viewport: [i32; 4],
    /// A scissor box in the framebuffer's pixels, or `None` for all of it
    pub clip: Option<[i32; 4]>,
    pub area: (u32, u32),
    pub turned: bool,
}

/// Draws widget scenes into a `Target`.
pub struct ShapePainter {
    program: glow::Program,
    vertices: glow::VertexArray,
    buffer: glow::Buffer,
    area: Option<glow::UniformLocation>,
    turned: Option<glow::UniformLocation>,
    /// Text lines, images and gradient ramps
    colours: Atlas,
    /// Curves and graph points
    floats: Atlas,
    /// What didn't fit an atlas, by key, each a texture of its own
    own: HashMap<u64, Uploaded>,
    /// Offscreen layers for groups, reused frame to frame in the order they're drawn
    layers: Vec<Layer>,
    used_layers: usize,
    /// This frame's drawn layers, by the address of the group shape they're for
    drawn: HashMap<usize, DrawnLayer>,
    frame: u64,
    /// What drawing has cost since `take_counts`
    pub counts: Counts,
}

/// What the painter did, to see where its time goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub batches: u32,
    pub uploads: u32,
    pub groups: u32,
    pub batch_time: std::time::Duration,
    pub group_time: std::time::Duration,
}

impl ShapePainter {
    /// What it's done since the last call, starting the count again.
    pub fn take_counts(&mut self) -> Counts {
        std::mem::take(&mut self.counts)
    }
}

/// A group's layer, drawn this frame, and how it's placed.
#[derive(Clone, Copy)]
struct DrawnLayer {
    texture: glow::Texture,
    /// The part of the layer that holds something
    source: Area,
    group: Area,
    effect: Effect,
    area: (u32, u32),
}

impl DrawnLayer {
    /// Its quad, turned and scaled about the group's centre.
    fn push(&self, vertices: &mut Vec<f32>) {
        let s = self.source;
        let corners = [(s.x, s.y), (s.x + s.w, s.y), (s.x, s.y + s.h), (s.x + s.w, s.y + s.h)];
        let draw = layer_draw(s, self.area, self.effect);
        for corner in [0, 1, 2, 2, 1, 3] {
            let local = corners[corner];
            push_vertex(vertices, self.effect.place(self.group, local), local, &draw);
        }
    }
}

/// The parameters of a layer as big as `area`, faded by `effect`. Its quad, the part of it in `source`,
/// isn't turned or scaled yet.
fn layer_draw(source: Area, area: (u32, u32), effect: Effect) -> Draw {
    Draw {
        kind: ShapeKind::Layer,
        quad: [source.x, source.y, source.w, source.h],
        a: [0.0, 0.0, area.0 as f32, area.1 as f32],
        b: [effect.alpha, 0.0, 0.0, 0.0],
        first: [0.0; 4],
        second: [0.0; 4],
        paint_kind: PaintKind::Solid,
        paint: [0.0; 4],
        colour_at: [0.0, 0.0, 1.0, 1.0],
        data_at: [0.0; 4],
    }
}

/// A group's offscreen picture: a texture with a framebuffer to draw into it.
struct Layer {
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
    size: (u32, u32),
}

impl ShapePainter {
    pub fn new(gl: &glow::Context) -> Result<Self> {
        Self::with_colour_atlas(gl, COLOUR_ATLAS)
    }

    fn with_colour_atlas(gl: &glow::Context, colour_atlas: (u32, u32)) -> Result<Self> {
        // SAFETY: the caller has the context current; every object is checked.
        unsafe {
            let program = link(gl, VERTEX, FRAGMENT)?;
            let at = |name: &str| gl.get_uniform_location(program, name);
            gl.use_program(Some(program));
            gl.uniform_1_i32(at("image").as_ref(), 0);
            gl.uniform_1_i32(at("data").as_ref(), 1);
            let vertices = gl.create_vertex_array().map_err(|e| anyhow!("creating a vertex array: {e}"))?;
            let buffer = gl.create_buffer().map_err(|e| anyhow!("creating a vertex buffer: {e}"))?;
            gl.bind_vertex_array(Some(vertices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            let stride = (VERTEX_FLOATS * 4) as i32;
            let mut offset = 0;
            for (location, floats) in [(0, 2), (1, 1), (2, 4), (3, 4), (4, 4), (5, 4), (6, 1), (7, 4), (8, 2), (9, 4), (10, 4)] {
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_pointer_f32(location, floats, glow::FLOAT, false, stride, offset * 4);
                offset += floats;
            }
            Ok(Self { program, vertices, buffer, area: at("area"), turned: at("turned"), colours: Atlas::new(gl, colour_atlas, Texels::Rgba8, 1, glow::LINEAR, UPLOAD_UNIT)?,
                floats: Atlas::new(gl, DATA_ATLAS, Texels::Rgba32f, 0, glow::NEAREST, UPLOAD_UNIT)?,
                own: HashMap::new(),
                layers: Vec::new(),
                used_layers: 0,
                drawn: HashMap::new(),
                frame: 0,
                counts: Counts::default(),
            })
        }
    }

    /// Draws one widget's `shapes` into `target`, the widget's own pixels starting at `origin` of the
    /// viewport. Shapes blend over what's there, so clear the widget's box first. Group layers
    /// not drawn yet by `draw_layers` are drawn first, which breaks the target's render pass: call
    /// `draw_layers` for every scene before drawing any.
    pub fn draw(&mut self, gl: &glow::Context, shapes: &[Shape], origin: (f32, f32), target: &Target) -> Result<()> {
        self.draw_layers(gl, shapes, origin, target.area)?;
        self.draw_shapes(gl, shapes, origin, target)
    }

    /// Draws the layer of every group in `shapes`, innermost first, each into its own offscreen
    /// image. Done before the target is drawn into, so its render pass isn't broken. On a tile-based
    /// GPU each switch of framebuffer writes out and reloads every tile, which is what this saves.
    pub fn draw_layers(&mut self, gl: &glow::Context, shapes: &[Shape], origin: (f32, f32), area: (u32, u32)) -> Result<()> {
        for shape in shapes {
            let Shape::Group { area: group, effect, shapes: inside } = shape else { continue };
            let key = std::ptr::from_ref(shape) as usize;
            if self.drawn.contains_key(&key) {
                continue;
            }
            self.draw_layers(gl, inside, origin, area)?;
            let started = std::time::Instant::now();
            if let Some(drawn) = self.draw_layer(gl, inside, *group, *effect, origin, area)? {
                self.drawn.insert(key, drawn);
            }
            self.counts.groups += 1;
            self.counts.group_time += started.elapsed();
        }
        Ok(())
    }

    /// One group's layer: its shapes drawn unturned, cut to the group's box if it clips. Only the part
    /// of the layer the group uses is cleared and drawn. `None` when it holds nothing.
    fn draw_layer(&mut self, gl: &glow::Context, shapes: &[Shape], group: Area, effect: Effect, origin: (f32, f32), area: (u32, u32)) -> Result<Option<DrawnLayer>> {
        let Some(LayerBoxes { group, source, used, drawn_in }) = layer_boxes(shapes, group, effect, origin, area) else { return Ok(None) };
        let index = self.used_layers;
        self.used_layers += 1;
        let layer = self.layer(gl, index, area)?;
        let into_layer = Target { framebuffer: Some(layer.framebuffer), viewport: [0, 0, area.0 as i32, area.1 as i32], clip: Some(used), area, turned: false };
        self.begin(gl, &into_layer);
        // SAFETY: the caller has the context current; the layer is live and bound.
        unsafe {
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.draw_shapes(gl, shapes, origin, &Target { clip: Some(drawn_in), ..into_layer })?;
        Ok(Some(DrawnLayer { texture: layer.texture, source, group, effect, area }))
    }

    /// The shapes' vertices gathered into one upload, then drawn in batches that each change only the
    /// textures that differ. A group draws as its layer, which `draw_layers` made.
    fn draw_shapes(&mut self, gl: &glow::Context, shapes: &[Shape], origin: (f32, f32), target: &Target) -> Result<()> {
        let mut vertices = Vec::new();
        let mut batches: Vec<(Bound, usize)> = Vec::new();
        let mut bound = Bound::default();
        for shape in shapes {
            let before = vertices.len();
            let atlases = Bound { image: Some(self.colours.texture()), data: Some(self.floats.texture()) };
            let wanted = if let Shape::Group { .. } = shape {
                let Some(drawn) = self.drawn.get(&(std::ptr::from_ref(shape) as usize)) else { continue };
                drawn.push(&mut vertices);
                Bound { image: Some(drawn.texture), data: bound.data.or(atlases.data) }
            } else {
                let Some((draw, needs)) = Self::prepare(shape, origin) else { continue };
                let (draw, reads) = self.place(gl, draw, &needs)?;
                push_quad(&mut vertices, &draw);
                Bound { image: reads.image.or(bound.image).or(atlases.image), data: reads.data.or(bound.data).or(atlases.data) }
            };
            if wanted != bound || batches.is_empty() {
                batches.push((wanted, before / VERTEX_FLOATS));
                bound = wanted;
            }
        }
        if vertices.is_empty() {
            return Ok(());
        }
        let started = std::time::Instant::now();
        self.begin(gl, target);
        let total = vertices.len() / VERTEX_FLOATS;
        // SAFETY: the caller has the context current; the painter's buffer is bound by `begin`.
        unsafe { gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of(&vertices), glow::STREAM_DRAW) };
        let mut was = Bound::default();
        for (i, &(wanted, first)) in batches.iter().enumerate() {
            let next = batches.get(i + 1).map_or(total, |&(_, first)| first);
            // SAFETY: the caller has the context current; every texture is live.
            unsafe {
                bind_changes(gl, was, wanted);
                gl.draw_arrays(glow::TRIANGLES, first as i32, (next - first) as i32);
            }
            was = wanted;
            self.counts.batches += 1;
        }
        // SAFETY: the caller has the context current.
        unsafe { gl.disable(glow::BLEND) };
        self.counts.batch_time += started.elapsed();
        Ok(())
    }

    /// Everything a draw sets: where it draws, the program, buffers and blending.
    fn begin(&self, gl: &glow::Context, target: &Target) {
        let [x, y, w, h] = target.viewport;
        // SAFETY: the caller has the context current; every object was made by `new` or the caller.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, target.framebuffer);
            gl.viewport(x, y, w, h);
            match target.clip {
                Some([cx, cy, cw, ch]) => {
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(cx, cy, cw, ch);
                }
                None => gl.disable(glow::SCISSOR_TEST),
            }
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.uniform_2_f32(self.area.as_ref(), target.area.0 as f32, target.area.1 as f32);
            gl.uniform_1_i32(self.turned.as_ref(), i32::from(target.turned));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    /// The `index`th layer drawn this frame, made or remade at `size`.
    fn layer(&mut self, gl: &glow::Context, depth: usize, size: (u32, u32)) -> Result<Layer> {
        if let Some(layer) = self.layers.get(depth)
            && layer.size == size
        {
            return Ok(Layer { ..*layer });
        }
        // SAFETY: the caller has the context current; each object is checked.
        let layer = unsafe {
            let texture = gl.create_texture().map_err(|e| anyhow!("creating a group layer: {e}"))?;
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size.0 as i32, size.1 as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
            }
            // Without a filter that needs no mipmaps the texture is incomplete, and reads as nothing
            for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::LINEAR as i32);
            }
            let framebuffer = gl.create_framebuffer().map_err(|e| anyhow!("creating a group framebuffer: {e}"))?;
            let previous = gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, previous);
            ensure!(status == glow::FRAMEBUFFER_COMPLETE, "a group layer isn't a complete framebuffer ({status:#x})");
            Layer { texture, framebuffer, size }
        };
        if let Some(old) = self.layers.get(depth) {
            // SAFETY: the caller has the context current; the old layer is ours and replaced.
            unsafe {
                gl.delete_framebuffer(old.framebuffer);
                gl.delete_texture(old.texture);
            }
            self.layers[depth] = Layer { ..layer };
        } else {
            self.layers.push(Layer { ..layer });
        }
        Ok(layer)
    }

    /// Redraws `parts` of the picture that's `at` a place in `framebuffer`, each with all of `scenes` in
    /// it, in order, and ends the frame. Both are as they are before the picture is turned.
    pub fn redraw(&mut self, gl: &glow::Context, scenes: &[Scene], parts: &[Rect], framebuffer: Option<glow::Framebuffer>, at: Rect, turned: bool) -> Result<()> {
        let area = (at.w, at.h);
        let viewport = [at.x, at.y, at.w, at.h].map(|side| side as i32);
        let scissor = |part: Rect| {
            let part = if turned { part.turned(area) } else { part };
            [at.x + part.x, at.y + part.y, part.w, part.h].map(|side| side as i32)
        };
        // Every group layer first, so the framebuffer's render pass isn't broken by switching to them
        for scene in scenes.iter().filter(|scene| parts.iter().any(|part| part.intersection(scene.clip).is_some())) {
            self.draw_layers(gl, scene.shapes, scene.origin, area)?;
        }
        for &part in parts {
            let [x, y, w, h] = scissor(part);
            // SAFETY: the caller has the context current, and made the framebuffer.
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, framebuffer);
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(x, y, w, h);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
            for scene in scenes {
                let Some(clip) = scene.clip.intersection(part) else { continue };
                self.draw(gl, scene.shapes, scene.origin, &Target { framebuffer, viewport, clip: Some(scissor(clip)), area, turned })?;
            }
        }
        // SAFETY: the caller has the context current.
        unsafe { gl.disable(glow::SCISSOR_TEST) };
        self.end_frame(gl);
        Ok(())
    }

    /// Lets go of bitmaps no scene has used for a while, and of this frame's layers; call once per frame.
    pub fn end_frame(&mut self, gl: &glow::Context) {
        self.frame += 1;
        self.used_layers = 0;
        self.drawn.clear();
        let frame = self.frame;
        let keep_since = frame.saturating_sub(KEEP_UNUSED_FRAMES);
        self.colours.let_go_before(keep_since);
        self.floats.let_go_before(keep_since);
        self.own.retain(|_, uploaded| {
            let keep = uploaded.used >= keep_since;
            if !keep {
                // SAFETY: the caller has the context current; the texture is ours and unused from now.
                unsafe { gl.delete_texture(uploaded.texture) };
            }
            keep
        });
    }

    /// Lets go of bitmaps that won't be drawn again, by their own keys.
    pub fn forget(&mut self, gl: &glow::Context, bitmaps: &[u64]) {
        for key in bitmaps.iter().map(|&bitmap| bitmap_key(bitmap)) {
            self.colours.forget(key);
            if let Some(uploaded) = self.own.remove(&key) {
                // SAFETY: the caller has the context current; the texture is ours and unused from now.
                unsafe { gl.delete_texture(uploaded.texture) };
            }
        }
    }

    /// The shader's parameters for `shape` and what it needs bound; `None` when it covers nothing.
    fn prepare(shape: &Shape, origin: (f32, f32)) -> Option<(Draw, Needs)> {
        let (none, (ox, oy)) = ([0.0; 4], origin);
        Some(match shape {
            Shape::Rect { area, fill, stroke, radius } => prepare_rect(*area, fill.as_ref(), *stroke, *radius, origin),
            Shape::Group { .. } => return None,
            Shape::Shadow { area, radius, blur, color } => {
                let reach = blur / 2.0 + FRINGE;
                let (x, y) = (ox + area.x, oy + area.y);
                let draw = Draw {
                    kind: ShapeKind::Shadow,
                    quad: [x - reach, y - reach, area.w + 2.0 * reach, area.h + 2.0 * reach],
                    a: [x + area.w / 2.0, y + area.h / 2.0, area.w / 2.0, area.h / 2.0],
                    b: [*radius, *blur, 0.0, 0.0],
                    first: premultiplied(*color),
                    second: none,
                    paint_kind: PaintKind::Solid,
                    paint: none,
                    colour_at: [0.0; 4],
                    data_at: [0.0; 4],
                };
                (draw, Needs::default())
            }
            Shape::Arc { cx, cy, r, from, to, width, color } => {
                let (start, end) = if to >= from { (*from, *to) } else { (*to, *from) };
                let reach = r + width / 2.0 + FRINGE;
                let (x, y) = (ox + cx, oy + cy);
                let draw = Draw {
                    kind: ShapeKind::Arc,
                    quad: [x - reach, y - reach, 2.0 * reach, 2.0 * reach],
                    a: [x, y, *r, width / 2.0],
                    b: [start.to_radians(), (end - start).to_radians(), 0.0, 0.0],
                    first: premultiplied(*color),
                    second: none,
                    paint_kind: PaintKind::Solid,
                    paint: none,
                    colour_at: [0.0; 4],
                    data_at: [0.0; 4],
                };
                (draw, Needs::default())
            }
            Shape::Graph { points, bottom, width, color, fill } => prepare_graph(points, *bottom, *width, *color, *fill, origin)?,
            Shape::Bitmap { bitmap, part, area, radius, filter, clip, tint } => {
                let (x, y) = (ox + area.x, oy + area.y);
                let (mut left, mut right) = (x, x + area.w);
                if let Some((from, to)) = clip {
                    left = left.max(ox + from);
                    right = right.min(ox + to);
                }
                if right <= left || area.h <= 0.0 {
                    return None;
                }
                let texels = part.map_or((bitmap.width, bitmap.height), |part| (part.w, part.h));
                let draw = Draw {
                    kind: ShapeKind::Bitmap,
                    quad: [left, y, right - left, area.h],
                    a: [x, y, area.w, area.h],
                    b: [*radius, texels.0 as f32, texels.1 as f32, filter_code(*filter)],
                    first: tint.map_or(UNTINTED, premultiplied),
                    second: none,
                    paint_kind: PaintKind::Solid,
                    paint: none,
                    colour_at: [0.0; 4],
                    data_at: [0.0; 4],
                };
                (draw, Needs { bitmap: Some(Arc::clone(bitmap)), part: *part, ..Needs::default() })
            }
            Shape::Path { curves, bounds, area, paint } => prepare_path(curves, *bounds, *area, paint, origin),
        })
    }

    /// Places what `draw` needs in the atlases. Returns it with where that is, and the textures it reads.
    fn place(&mut self, gl: &glow::Context, mut draw: Draw, needs: &Needs) -> Result<(Draw, Bound)> {
        let mut reads = Bound::default();
        if let Some(bitmap) = &needs.bitmap {
            let Pixels::Rgba(rgba) = &bitmap.pixels else { anyhow::bail!("only Murrine draws ASTC pictures") };
            let placed = self.place_colour(gl, bitmap_key(bitmap.key), (bitmap.width, bitmap.height), rgba)?;
            draw.colour_at = corners(part_at(placed.at, needs.part), placed.size);
            reads.image = Some(placed.texture);
        }
        if let Some(ramp) = &needs.ramp {
            let placed = self.place_colour(gl, key_of(Data::Ramp, ramp), (RAMP_SAMPLES as u32, 1), ramp)?;
            draw.colour_at = placed.ramp_ends();
            reads.image = Some(placed.texture);
        }
        if let Some((kind, texels)) = &needs.data {
            let placed = self.place_floats(gl, key_of(*kind, bytes_of(texels)), texels)?;
            draw.data_at = [placed.at[0] as f32, placed.at[1] as f32, placed.at[2] as f32, 0.0];
            reads.data = Some(placed.texture);
        }
        Ok((draw, reads))
    }

    /// Where colour data `key` is: in the colour atlas, uploaded the first time, or a texture of its
    /// own if it doesn't fit.
    fn place_colour(&mut self, gl: &glow::Context, key: u64, size: (u32, u32), rgba: &[u8]) -> Result<Placed> {
        if let Some(at) = self.colours.place(gl, key, size, rgba, self.frame)? {
            return Ok(Placed { texture: self.colours.texture(), at, size: self.colours.size() });
        }
        let texture = self.own_texture(gl, key, size, rgba, Texels::Rgba8)?;
        Ok(Placed { texture, at: [0, 0, size.0, size.1], size })
    }

    /// Where float data `key` is (RGBA texels, in rows of the float atlas's width): in the float atlas,
    /// or a texture of its own if it doesn't fit.
    fn place_floats(&mut self, gl: &glow::Context, key: u64, texels: &[f32]) -> Result<Placed> {
        let count = (texels.len() / 4).max(1) as u32;
        let width = count.min(DATA_ATLAS.0);
        let rows = count.div_ceil(width);
        let mut padded = texels.to_vec();
        padded.resize((width * rows * 4) as usize, 0.0);
        if let Some(at) = self.floats.place(gl, key, (width, rows), bytes_of(&padded), self.frame)? {
            return Ok(Placed { texture: self.floats.texture(), at, size: self.floats.size() });
        }
        let texture = self.own_texture(gl, key, (width, rows), bytes_of(&padded), Texels::Rgba32f)?;
        Ok(Placed { texture, at: [0, 0, width, rows], size: (width, rows) })
    }

    /// A texture of its own for what didn't fit an atlas, made once per key.
    fn own_texture(&mut self, gl: &glow::Context, key: u64, (w, h): (u32, u32), bytes: &[u8], texels: Texels) -> Result<glow::Texture> {
        let frame = self.frame;
        if let Some(uploaded) = self.own.get_mut(&key) {
            uploaded.used = frame;
            return Ok(uploaded.texture);
        }
        let (inner, format, kind, filter) = match texels {
            Texels::Rgba8 => (glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE, glow::LINEAR),
            Texels::Rgba32f => (glow::RGBA32F, glow::RGBA, glow::FLOAT, glow::NEAREST),
        };
        // SAFETY: the caller has the context current; the texture is checked.
        unsafe {
            let texture = gl.create_texture().map_err(|e| anyhow!("creating a texture: {e}"))?;
            gl.active_texture(UPLOAD_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, w as i32, h as i32, 0, format, kind, glow::PixelUnpackData::Slice(Some(bytes)));
            for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, filter as i32);
            }
            for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            self.own.insert(key, Uploaded { texture, used: frame });
            self.counts.uploads += 1;
            Ok(texture)
        }
    }
}

/// Transparent pixels kept around what a group layer holds when it's placed.
const LAYER_MARGIN: f32 = 2.0;

/// A group's box in the viewport, the part of its layer that holds something, then in whole pixels:
/// what of the layer is cleared, and what its shapes are cut to.
struct LayerBoxes {
    group: Area,
    source: Area,
    used: [i32; 4],
    drawn_in: [i32; 4],
}

/// `None` when the layer holds nothing.
fn layer_boxes(shapes: &[Shape], group: Area, effect: Effect, origin: (f32, f32), area: (u32, u32)) -> Option<LayerBoxes> {
    let group = Area { x: origin.0 + group.x, y: origin.1 + group.y, ..group };
    let held = shapes.iter().filter_map(|shape| extent(shape, origin)).reduce(union)?;
    let held = if effect.clip { intersection(held, group) } else { held };
    let whole = Area { x: 0.0, y: 0.0, w: area.0 as f32, h: area.1 as f32 };
    // What the layer holds, with a transparent margin so the turned quad's edges are smoothed by
    // filtering, as the rasteriser's are
    let source = intersection(grown(held, LAYER_MARGIN), whole);
    if source.w <= 0.0 || source.h <= 0.0 {
        return None;
    }
    let (left, top) = (source.x.floor(), source.y.floor());
    let used = [left as i32, top as i32, (source.x + source.w - left).ceil() as i32, (source.y + source.h - top).ceil() as i32];
    let drawn_in = if effect.clip {
        let (gx, gy) = (group.x.floor(), group.y.floor());
        [gx as i32, gy as i32, (group.x + group.w - gx).ceil() as i32, (group.y + group.h - gy).ceil() as i32]
    } else {
        used
    };
    Some(LayerBoxes { group, source, used, drawn_in })
}

/// The box a shape draws in, with `origin` added; `None` when it draws nothing.
fn extent(shape: &Shape, (ox, oy): (f32, f32)) -> Option<Area> {
    let at = |a: Area| Area { x: ox + a.x, y: oy + a.y, ..a };
    Some(match shape {
        Shape::Rect { area, stroke, .. } => grown(at(*area), stroke.map_or(0.0, |(_, w)| w / 2.0) + FRINGE),
        Shape::Shadow { area, blur, .. } => grown(at(*area), blur / 2.0 + FRINGE),
        Shape::Arc { cx, cy, r, width, .. } => grown(at(Area { x: *cx, y: *cy, w: 0.0, h: 0.0 }), r + width / 2.0 + FRINGE),
        Shape::Graph { points, bottom, width, .. } => {
            let (left, right) = (points.first()?.0, points.last()?.0);
            let top = points.iter().map(|(_, y)| *y).fold(f32::INFINITY, f32::min);
            grown(at(Area { x: left, y: top, w: right - left, h: bottom.max(top) - top }), width / 2.0 + FRINGE)
        }
        Shape::Bitmap { area, .. } => at(*area),
        Shape::Path { bounds, .. } => grown(at(*bounds), FRINGE),
        Shape::Group { area, effect, shapes } => {
            let inside = shapes.iter().filter_map(|s| extent(s, (ox, oy))).reduce(union)?;
            let box_ = at(*area);
            let held = if effect.clip { intersection(inside, box_) } else { inside };
            let corners = [(held.x, held.y), (held.x + held.w, held.y), (held.x, held.y + held.h), (held.x + held.w, held.y + held.h)].map(|c| effect.place(box_, c));
            let (left, right) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), (x, _)| (l.min(*x), r.max(*x)));
            let (top, bottom) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), (_, y)| (t.min(*y), b.max(*y)));
            Area { x: left, y: top, w: right - left, h: bottom - top }
        }
    })
}

fn grown(area: Area, by: f32) -> Area {
    Area { x: area.x - by, y: area.y - by, w: area.w + 2.0 * by, h: area.h + 2.0 * by }
}

fn union(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}

fn intersection(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Area { x, y, w: ((a.x + a.w).min(b.x + b.w) - x).max(0.0), h: ((a.y + a.h).min(b.y + b.h) - y).max(0.0) }
}

/// Two triangles covering `draw`'s quad, each vertex carrying the shape's parameters.
fn push_quad(batch: &mut Vec<f32>, draw: &Draw) {
    let [x, y, w, h] = draw.quad;
    for corner in [(x, y), (x + w, y), (x, y + h), (x, y + h), (x + w, y), (x + w, y + h)] {
        push_vertex(batch, corner, corner, draw);
    }
}

/// One vertex: where it goes on screen, and where that is in the shape's own coordinates.
fn push_vertex(batch: &mut Vec<f32>, (x, y): (f32, f32), (lx, ly): (f32, f32), draw: &Draw) {
    batch.extend_from_slice(&[x, y, draw.kind as u32 as f32]);
    for vector in [draw.a, draw.b, draw.first, draw.second] {
        batch.extend_from_slice(&vector);
    }
    batch.push(draw.paint_kind as u32 as f32);
    batch.extend_from_slice(&draw.paint);
    batch.extend_from_slice(&[lx, ly]);
    batch.extend_from_slice(&draw.colour_at);
    batch.extend_from_slice(&draw.data_at);
}

/// Binds what differs between `bound` and `wanted`: the colour texture on unit 0, the float one on 1.
unsafe fn bind_changes(gl: &glow::Context, bound: Bound, wanted: Bound) {
    // SAFETY: the caller has the context current and every texture live.
    unsafe {
        for (unit, was, now) in [(glow::TEXTURE0, bound.image, wanted.image), (glow::TEXTURE1, bound.data, wanted.data)] {
            if now != was && now.is_some() {
                gl.active_texture(unit);
                gl.bind_texture(glow::TEXTURE_2D, now);
            }
        }
        gl.active_texture(glow::TEXTURE0);
    }
}

/// What `shadeBitmap` multiplies a bitmap by when it has no tint
const UNTINTED: [f32; 4] = [1.0; 4];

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

/// What the widget shader's `shadeBitmap` reads from `b.w`
fn filter_code(filter: Filter) -> f32 {
    match filter {
        Filter::Linear => 0.0,
        Filter::Nearest => 1.0,
        Filter::Pixel => 2.0,
    }
}

#[cfg(target_os = "linux")]
pub mod murrine;
#[cfg(target_os = "linux")]
pub mod murrine_display;
pub mod plan;
pub mod rect;
pub mod screen;
#[cfg(all(test, windows))]
mod scenes;
#[cfg(all(test, windows))]
mod captures;

#[cfg(all(test, windows))]
mod tests {
    use glassdeck_widget::{Align, Area, Color, Command, Effect, Paint, Shadow, VectorPath, built_in_font, rasterised_and_scene};

    use super::*;
    use crate::offscreen::Offscreen;

    pub(super) const SIZE: (u32, u32) = (320, 160);

    pub(super) fn color(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }

    /// One of each command, including translucent ones and strokes, where the two drawings could differ.
    pub(super) fn commands() -> Vec<Command> {
        vec![
            Command::Rect { area: Area { x: 8.0, y: 8.0, w: 140.0, h: 60.0 }, fill: Some(color(40, 90, 200, 255).into()), stroke: Some((color(255, 255, 255, 200), 2.0)), radius: 12.0, shadow: None },
            Command::Rect { area: Area { x: 20.5, y: 80.0, w: 90.0, h: 30.0 }, fill: Some(color(250, 60, 60, 128).into()), stroke: None, radius: 0.0, shadow: None },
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

    /// Paths: curves, a cubic, a hole by winding, a translucent fill, and strokes with round joins.
    pub(super) fn paths() -> Vec<Command> {
        let path = |data: &str, viewbox| std::sync::Arc::new(VectorPath::from_svg(data, viewbox).unwrap());
        vec![
            Command::Path {
                path: path("M12 2 C17.5 2 22 6.5 22 12 C22 17.5 17.5 22 12 22 C6.5 22 2 17.5 2 12 C2 6.5 6.5 2 12 2 Z M12 7 L7 17 L17 17 Z", Some([0.0, 0.0, 24.0, 24.0])),
                area: Area { x: 10.0, y: 10.0, w: 96.0, h: 96.0 },
                fill: Some(color(255, 209, 102, 255).into()),
                stroke: None,
            },
            Command::Path {
                path: path("M0 40 Q40 -20 80 40 T160 40", None),
                area: Area { x: 130.0, y: 20.0, w: 160.0, h: 60.0 },
                fill: None,
                stroke: Some((color(106, 168, 255, 255), 4.0)),
            },
            Command::Path {
                path: path("M10 10 H90 V60 H10 Z", None),
                area: Area { x: 120.0, y: 80.0, w: 100.0, h: 70.0 },
                fill: Some(color(250, 60, 60, 128).into()),
                stroke: Some((color(255, 255, 255, 220), 3.0)),
            },
        ]
    }

    /// Gradients: linear at a slant, three stops with a translucent one, radial, and one in a path.
    pub(super) fn gradients() -> Vec<Command> {
        let rect = |x: f32, y: f32, fill: Paint| Command::Rect { area: Area { x, y, w: 140.0, h: 64.0 }, fill: Some(fill), stroke: None, radius: 10.0, shadow: None };
        vec![
            rect(8.0, 8.0, Paint::Linear { colors: vec![color(255, 122, 0, 255), color(255, 209, 102, 255)], angle: 60.0 }),
            rect(160.0, 8.0, Paint::Linear { colors: vec![color(106, 168, 255, 255), color(255, 255, 255, 60), color(62, 207, 142, 255)], angle: 180.0 }),
            rect(8.0, 84.0, Paint::Radial { colors: vec![color(255, 255, 255, 230), color(40, 90, 200, 0)] }),
            Command::Path {
                path: std::sync::Arc::new(VectorPath::from_svg("M0 60 L60 0 L120 60 Z", None).unwrap()),
                area: Area { x: 170.0, y: 88.0, w: 120.0, h: 60.0 },
                fill: Some(Paint::Linear { colors: vec![color(229, 72, 77, 255), color(255, 209, 102, 255)], angle: 90.0 }),
                stroke: None,
            },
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
        let target = Target { framebuffer: Some(offscreen.framebuffer()), viewport: [0, 0, SIZE.0 as i32, SIZE.1 as i32], clip: None, area: SIZE, turned };
        painter.draw(gl, shapes, (0.0, 0.0), &target).unwrap();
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
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&commands(), SIZE, font).unwrap();
        // The rasteriser's premultiplied ARGB is the picture over black, as the cleared framebuffer is.
        let cpu: Vec<u32> = argb.iter().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, false);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    #[test]
    fn the_gpu_draws_paths_as_the_rasteriser_does() {
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&paths(), SIZE, font).unwrap();
        let cpu: Vec<u32> = argb.iter().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, false);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    /// Shadows: blurred and moved, under a translucent card, and a hard one with no blur.
    pub(super) fn shadows() -> Vec<Command> {
        let card = |x: f32, y: f32, fill: Color, shadow: Shadow| Command::Rect {
            area: Area { x, y, w: 120.0, h: 60.0 },
            fill: Some(fill.into()),
            stroke: None,
            radius: 12.0,
            shadow: Some(shadow),
        };
        vec![
            Command::Rect { area: Area { x: 0.0, y: 0.0, w: 320.0, h: 160.0 }, fill: Some(color(40, 46, 58, 255).into()), stroke: None, radius: 0.0, shadow: None },
            card(20.0, 20.0, color(240, 240, 245, 255), Shadow { color: color(0, 0, 0, 200), blur: 16.0, offset: (4.0, 8.0) }),
            card(180.0, 20.0, color(106, 168, 255, 120), Shadow { color: color(255, 209, 102, 255), blur: 24.0, offset: (0.0, 0.0) }),
            card(100.0, 92.0, color(229, 72, 77, 255), Shadow { color: color(0, 0, 0, 255), blur: 0.0, offset: (6.0, 6.0) }),
        ]
    }

    /// Groups: a turned and faded card with text, a scaled one that clips what spills out, and one in another.
    pub(super) fn groups() -> Vec<Command> {
        let card = |x: f32, y: f32, fill: Color| Command::Rect { area: Area { x, y, w: 100.0, h: 60.0 }, fill: Some(fill.into()), stroke: None, radius: 10.0, shadow: None };
        let text = |x: f32, y: f32| Command::Text { text: "Turned".into(), x, y, size: 20.0, color: Color::WHITE, align: Align::Left, fit: None, font: None };
        let group = |area: Area, effect: Effect, commands: Vec<Command>| Command::Group { area, effect, commands };
        vec![
            group(
                Area { x: 20.0, y: 40.0, w: 100.0, h: 60.0 },
                Effect { alpha: 0.7, rotate: 20.0, scale: 1.0, clip: false },
                vec![card(20.0, 40.0, color(106, 168, 255, 255)), card(60.0, 70.0, color(229, 72, 77, 200)), text(30.0, 50.0)],
            ),
            group(
                Area { x: 160.0, y: 20.0, w: 120.0, h: 60.0 },
                Effect { alpha: 1.0, rotate: 0.0, scale: 1.2, clip: true },
                vec![card(140.0, 10.0, color(62, 207, 142, 255))],
            ),
            group(
                Area { x: 170.0, y: 100.0, w: 120.0, h: 50.0 },
                Effect { alpha: 0.8, rotate: -10.0, scale: 1.0, clip: false },
                vec![group(Area { x: 180.0, y: 105.0, w: 90.0, h: 40.0 }, Effect { alpha: 1.0, rotate: 30.0, scale: 0.8, clip: true }, vec![card(180.0, 100.0, color(255, 209, 102, 255))])],
            ),
        ]
    }

    #[test]
    fn the_gpu_draws_groups_as_the_rasteriser_does() {
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&groups(), SIZE, font).unwrap();
        let cpu: Vec<u32> = argb.iter().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, false);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    #[test]
    fn a_turned_panel_turns_groups_too() {
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&groups(), SIZE, font).unwrap();
        let cpu: Vec<u32> = argb.iter().rev().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, true);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    #[test]
    fn the_gpu_draws_shadows_as_the_rasteriser_does() {
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&shadows(), SIZE, font).unwrap();
        let cpu: Vec<u32> = argb.iter().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, false);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    #[test]
    fn the_gpu_draws_gradients_as_the_rasteriser_does() {
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&gradients(), SIZE, font).unwrap();
        let cpu: Vec<u32> = argb.iter().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, false);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    #[test]
    fn a_turned_panel_gets_the_same_drawing_a_half_turn_round() {
        let font = built_in_font();
        let (argb, shapes) = rasterised_and_scene(&commands(), SIZE, font).unwrap();
        let cpu: Vec<u32> = argb.iter().rev().map(|p| p & 0x00ff_ffff).collect();
        let gpu = gpu_drawing(&shapes, true);
        let (mean, far) = difference(&cpu, &gpu);
        assert!(mean < 2.0 && far < 0.01, "mean channel difference {mean:.2}, {:.2}% of pixels far off", far * 100.0);
    }

    /// A red and a blue 4x4 cell side by side, each with a pixel of its own edge around it, as sprite
    /// sheets are padded.
    fn red_and_blue_cells() -> Arc<Bitmap> {
        let (width, height) = (12, 6);
        let rgba = (0..height).flat_map(|_| (0..width).flat_map(|x| if x < 6 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })).collect();
        Arc::new(Bitmap { key: 77, width, height, pixels: Pixels::Rgba(rgba) })
    }

    /// One row of a red and a blue pixel stretched `width` wide by each filter, from x = 10
    fn red_then_blue(width: f32, filter: Filter) -> Vec<u32> {
        let bitmap = Arc::new(Bitmap { key: 78, width: 2, height: 1, pixels: Pixels::Rgba(vec![255, 0, 0, 255, 0, 0, 255, 255]) });
        let area = Area { x: 10.0, y: 10.0, w: width, h: 4.0 };
        let drawn = gpu_drawing(&[Shape::Bitmap { bitmap, part: None, area, radius: 0.0, filter, clip: None, tint: None }], false);
        let row = 11 * SIZE.0 as usize;
        drawn[row + 10..row + 10 + width.ceil() as usize].to_vec()
    }

    const RED: u32 = 0x00ff_0000;
    const BLUE: u32 = 0x0000_00ff;

    #[test]
    fn filters_spread_a_bitmaps_pixels_as_they_say() {
        let pure = |row: &[u32]| row.iter().filter(|&&p| p == RED || p == BLUE).count();
        assert_eq!(red_then_blue(8.0, Filter::Nearest), [RED, RED, RED, RED, BLUE, BLUE, BLUE, BLUE]);
        assert_eq!(red_then_blue(8.0, Filter::Pixel), red_then_blue(8.0, Filter::Nearest), "at a whole scale, pixel is nearest");
        assert!(pure(&red_then_blue(8.0, Filter::Linear)) < 6, "linear blends: {:x?}", red_then_blue(8.0, Filter::Linear));
        let nearest = red_then_blue(7.0, Filter::Nearest);
        assert_eq!(pure(&nearest), 7, "{nearest:x?}");
        let pixel = red_then_blue(7.0, Filter::Pixel);
        assert_eq!(pure(&pixel), 6, "only the pixel the edge crosses is blended: {pixel:x?}");
        assert_eq!((pixel[0], pixel[6]), (RED, BLUE));
    }

    #[test]
    fn a_tint_multiplies_a_bitmaps_colours() {
        let white = Arc::new(Bitmap { key: 79, width: 2, height: 2, pixels: Pixels::Rgba(vec![255; 16]) });
        let area = Area { x: 10.0, y: 10.0, w: 8.0, h: 8.0 };
        let tint = Color { r: 255, g: 0, b: 0, a: 255 };
        let drawn = gpu_drawing(&[Shape::Bitmap { bitmap: white, part: None, area, radius: 0.0, filter: Filter::Nearest, clip: None, tint: Some(tint) }], false);
        assert_eq!(drawn.iter().filter(|&&p| p == RED).count(), 64, "{:x?}", drawn.iter().filter(|&&p| p != 0).collect::<std::collections::BTreeSet<_>>());
    }

    #[test]
    fn part_of_a_bitmap_is_drawn_without_the_rest() {
        let blue = BitmapPart { x: 7, y: 1, w: 4, h: 4 };
        for (area, pixels) in [(Area { x: 10.0, y: 10.0, w: 48.0, h: 48.0 }, Some(48 * 48)), (Area { x: 70.25, y: 10.25, w: 13.0, h: 30.0 }, None)] {
            let shapes = [Shape::Bitmap { bitmap: red_and_blue_cells(), part: Some(blue), area, radius: 0.0, filter: Filter::Linear, clip: None, tint: None }];
            for turned in [false, true] {
                let drawn = gpu_drawing(&shapes, turned);
                assert!(drawn.iter().all(|p| p >> 16 & 0xff == 0), "some of the red cell was drawn");
                let blues = drawn.iter().filter(|&&p| p == 0x0000_00ff).count();
                assert!(blues > 0 && pixels.is_none_or(|pixels| blues == pixels), "{blues} blue pixels for {area:?}");
                assert!(drawn.iter().all(|&p| p == 0 || p == 0x0000_00ff), "every pixel is the blue cell or nothing");
            }
        }
    }
}
