//! The same drawing as `render`, handed to a GPU instead of rasterised: shapes stay shapes, and only
//! what a GPU can't draw well itself is made on the CPU, as bitmaps it reuses until they change. Each
//! text line is a bitmap (glyphs and their shadow), and each image is decoded once, an SVG at its size.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use anyhow::{Context, Result};
use fontdue::Font;
use glassdeck_luau::ResourceRef;
use resvg::tiny_skia::{Pixmap, Transform};

use super::{Area, Color, Command, Face, Image, ReadResource, ResourceCache, SHADOW_OFFSET, draw_line, graph_points};
use crate::text::{self, Scrolls};

/// Text bitmaps kept per module before the cache starts over.
const MAX_CACHED_TEXT: usize = 256;

/// Premultiplied RGBA, row by row. `key` names the content: the same key is the same pixels, so a GPU
/// uploads it once.
#[derive(Debug, PartialEq)]
pub struct Bitmap {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What a GPU draws for a widget, in the widget's own pixels, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// `stroke` is centred on the edge, as the rasteriser strokes it.
    Rect { area: Area, fill: Option<Color>, stroke: Option<(Color, f32)>, radius: f32 },
    /// Degrees, clockwise from 12 o'clock, with round caps.
    Arc { cx: f32, cy: f32, r: f32, from: f32, to: f32, width: f32, color: Color },
    /// A line through `points` (left to right) `width` wide, with round joins; `fill` paints down to
    /// `bottom` under it.
    Graph { points: Vec<(f32, f32)>, bottom: f32, width: f32, color: Color, fill: Option<Color> },
    /// `bitmap` stretched over `area`; `smooth` filters it, else it's drawn pixel for pixel. `clip`
    /// keeps only what's between two x positions.
    Bitmap { bitmap: Arc<Bitmap>, area: Area, radius: f32, smooth: bool, clip: Option<(f32, f32)> },
}

/// The bitmaps a module's scenes reuse: text lines by what they show, images by resource and size.
#[derive(Default)]
pub struct SceneCache {
    text: HashMap<u64, Arc<Bitmap>>,
    images: HashMap<(ResourceRef, u32, u32), Arc<Bitmap>>,
}

impl SceneCache {
    /// For a live resource that changed, so the next scene decodes the new bytes.
    pub fn forget(&mut self, resource: &ResourceRef) {
        self.images.retain(|(cached, _, _), _| cached != resource);
    }
}

/// `commands` as shapes, placed for `now` as `render` would place them.
pub fn scene(
    commands: &[Command],
    font: &Font,
    images: &mut ResourceCache,
    cache: &mut SceneCache,
    read_resource: ReadResource,
    scrolls: &mut Scrolls,
    now: Instant,
) -> Result<Vec<Shape>> {
    let mut shapes = Vec::new();
    for command in commands {
        match command {
            Command::Text { text, x, y, size, color, align, fit, font: chosen } => {
                let (face_font, glyphs) = images.text_font(chosen.as_ref(), font, read_resource)?;
                let measure = |line: &str, px: f32| line.chars().map(|c| face_font.metrics(c, px).advance_width).sum::<f32>();
                let laid = text::lay_out(text, *size, *align, *fit, &measure);
                let pan = laid.pan.map_or(0.0, |pan| pan.offset(scrolls.elapsed(&format!("{x},{y}:{text}"), now)));
                let clip = laid.clip.map(|w| (*x, *x + w));
                let mut face = Face { font: face_font, which: chosen.as_ref(), glyphs };
                for line in &laid.lines {
                    let at = (x + line.x - pan, y + line.y);
                    if let Some((bitmap, left, top)) = text_bitmap(&mut cache.text, &mut face, &line.text, at, laid.px, *color)? {
                        let area = Area { x: left, y: top, w: bitmap.width as f32, h: bitmap.height as f32 };
                        shapes.push(Shape::Bitmap { bitmap, area, radius: 0.0, smooth: false, clip });
                    }
                }
            }
            Command::Rect { area, fill, stroke, radius } => {
                if area.w > 0.0 && area.h > 0.0 {
                    shapes.push(Shape::Rect { area: *area, fill: *fill, stroke: *stroke, radius: radius.clamp(0.0, area.w.min(area.h) / 2.0) });
                }
            }
            Command::Bar { fraction, area, color } => {
                if area.w > 0.0 && area.h > 0.0 {
                    let radius = area.h / 2.0;
                    shapes.push(Shape::Rect { area: *area, fill: Some(color.with_alpha_scaled(64)), stroke: None, radius: radius.min(area.w / 2.0) });
                    let filled = Area { w: area.w * fraction.clamp(0.0, 1.0), ..*area };
                    if filled.w > 0.0 {
                        shapes.push(Shape::Rect { area: filled, fill: Some(*color), stroke: None, radius: radius.min(filled.w / 2.0) });
                    }
                }
            }
            Command::Graph { values, area, color, fill, min, max } => {
                if let Some(points) = graph_points(values, *area, *min, *max) {
                    shapes.push(Shape::Graph { points, bottom: area.y + area.h, width: 2.0, color: *color, fill: *fill });
                }
            }
            Command::Image { resource, area, radius } => {
                if let Some(bitmap) = image_bitmap(&mut cache.images, images, resource, *area, read_resource)? {
                    shapes.push(Shape::Bitmap { bitmap, area: *area, radius: *radius, smooth: true, clip: None });
                }
            }
            Command::Arc { cx, cy, r, from, to, width, color } => {
                shapes.push(Shape::Arc { cx: *cx, cy: *cy, r: *r, from: *from, to: *to, width: *width, color: *color });
            }
        }
    }
    Ok(shapes)
}

fn key_of(parts: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

/// One line of text with its shadow, as `draw_line` would draw it at `at`, cut to the pixels it
/// covers; with where its top-left goes. `None` when it covers nothing, such as a blank line.
fn text_bitmap(
    cache: &mut HashMap<u64, Arc<Bitmap>>,
    face: &mut Face,
    line: &str,
    at: (f32, f32),
    px: f32,
    color: Color,
) -> Result<Option<(Arc<Bitmap>, f32, f32)>> {
    // Glyphs land on whole pixels from the pen, so a line looks the same at any whole-pixel offset
    // but changes with the fraction; the fraction is part of what it shows.
    let (whole_x, whole_y) = (at.0.floor(), at.1.floor());
    let fraction = (at.0 - whole_x, at.1 - whole_y);
    let key = key_of((line, px.to_bits(), (color.r, color.g, color.b, color.a), face.which, fraction.0.to_bits(), fraction.1.to_bits()));
    let bounds = line_bounds(face, line, fraction, px);
    let Some((left, top, right, bottom)) = bounds else { return Ok(None) };
    if let Some(bitmap) = cache.get(&key) {
        return Ok(Some((Arc::clone(bitmap), whole_x + left as f32, whole_y + top as f32)));
    }
    let (w, h) = ((right - left) as u32, (bottom - top) as u32);
    let mut pixmap = Pixmap::new(w, h).context("a text line can't be empty")?;
    draw_line(&mut pixmap, face, line, (fraction.0 - left as f32, fraction.1 - top as f32), px, color, None);
    if cache.len() >= MAX_CACHED_TEXT {
        cache.clear();
    }
    let bitmap = Arc::new(Bitmap { key, width: w, height: h, rgba: pixmap.take() });
    cache.insert(key, Arc::clone(&bitmap));
    Ok(Some((bitmap, whole_x + left as f32, whole_y + top as f32)))
}

/// The pixels a line and its shadow cover when drawn at `at`: left, top, right, bottom.
fn line_bounds(face: &mut Face, line: &str, at: (f32, f32), px: f32) -> Option<(i32, i32, i32, i32)> {
    let ascent = face.font.horizontal_line_metrics(px).map_or(px * 0.8, |m| m.ascent);
    let baseline = at.1 + ascent;
    let mut bounds: Option<(i32, i32, i32, i32)> = None;
    for offset in [SHADOW_OFFSET, 0.0] {
        let mut pen = at.0 + offset;
        for c in line.chars() {
            let (metrics, _) = face.glyphs.glyph(face.font, face.which, c, px);
            if metrics.width > 0 && metrics.height > 0 {
                let gx = pen.round() as i32 + metrics.xmin;
                let gy = (baseline + offset).round() as i32 - metrics.ymin - metrics.height as i32;
                let glyph = (gx, gy, gx + metrics.width as i32, gy + metrics.height as i32);
                bounds = Some(bounds.map_or(glyph, |b| (b.0.min(glyph.0), b.1.min(glyph.1), b.2.max(glyph.2), b.3.max(glyph.3))));
            }
            pen += metrics.advance_width;
        }
    }
    bounds
}

/// An image at the size it's drawn: a PNG as decoded (the GPU scales it), an SVG drawn at that size.
fn image_bitmap(
    cache: &mut HashMap<(ResourceRef, u32, u32), Arc<Bitmap>>,
    images: &mut ResourceCache,
    resource: &ResourceRef,
    area: Area,
    read_resource: ReadResource,
) -> Result<Option<Arc<Bitmap>>> {
    let size = (area.w.round().max(1.0) as u32, area.h.round().max(1.0) as u32);
    let decoded = images.get(resource, read_resource)?;
    let Some(image) = decoded else { return Ok(None) };
    let cache_key = match image {
        Image::Raster(_) => (resource.clone(), 0, 0),
        Image::Vector(_) => (resource.clone(), size.0, size.1),
    };
    if let Some(bitmap) = cache.get(&cache_key) {
        return Ok(Some(Arc::clone(bitmap)));
    }
    let pixmap = match image {
        Image::Raster(pixmap) => pixmap.clone(),
        Image::Vector(tree) => {
            let mut pixmap = Pixmap::new(size.0, size.1).context("an image can't be empty")?;
            let natural = tree.size();
            let scale = Transform::from_scale(size.0 as f32 / natural.width(), size.1 as f32 / natural.height());
            resvg::render(tree, scale, &mut pixmap.as_mut());
            pixmap
        }
    };
    // Each decode is new pixels, even of the same resource (a live one that changed)
    static DECODED: AtomicU64 = AtomicU64::new(0);
    let key = key_of(("image", DECODED.fetch_add(1, Ordering::Relaxed)));
    let bitmap = Arc::new(Bitmap { key, width: pixmap.width(), height: pixmap.height(), rgba: pixmap.take() });
    cache.insert(cache_key, Arc::clone(&bitmap));
    Ok(Some(bitmap))
}
