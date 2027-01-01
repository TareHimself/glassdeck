//! The same drawing as `render`, handed to a GPU instead of rasterised: shapes stay shapes, and only
//! what a GPU can't draw well itself is made on the CPU, as bitmaps it reuses until they change. Each
//! text line is a bitmap (glyphs and their shadow), and each image is decoded once, an SVG at its size.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use fontdue::Font;
use glassdeck_luau::ResourceRef;
use resvg::tiny_skia::Transform;

use kurbo::{BezPath, Cap, CubicBez, Join, PathEl, Point, StrokeOpts};

use super::{Area, Color, Command, Effect, Face, Image, MAX_CACHED_BYTES, sheet_pixels, PATH_TOLERANCE, Paint, ReadResource, ResourceCache, SHADOW_OFFSET, check_picture_size, draw_line, graph_points, new_picture};
use crate::sprite::Sheet;
use crate::text::{self, Scrolls};

/// Text bitmaps kept per module before the cache starts over.
const MAX_CACHED_TEXT: usize = 256;

/// A picture for a GPU. `key` names the content: the same key is the same pixels, so a GPU uploads it
/// once.
#[derive(Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bitmap {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

/// How a bitmap's pixels are spread over the screen's when it's scaled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Filter {
    /// Blended with their neighbours
    #[default]
    Linear,
    /// Each screen pixel takes the nearest one
    Nearest,
    /// As `Nearest`, with the edges between them blended over one screen pixel: pixel art without
    /// uneven pixels at any scale
    Pixel,
}

impl Filter {
    pub fn parse(name: &str) -> anyhow::Result<Self> {
        Ok(match name {
            "linear" => Self::Linear,
            "nearest" => Self::Nearest,
            "pixel" => Self::Pixel,
            _ => anyhow::bail!("filter must be \"linear\", \"nearest\" or \"pixel\", not {name:?}"),
        })
    }
}

/// Premultiplied RGBA, as it's kept.
#[derive(Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Pixels {
    /// Row by row
    Rgba(Vec<u8>),
    /// ASTC 4x4 LDR blocks, row by row, as a board's images are. Only Murrine samples them.
    Astc4x4(Vec<u8>),
}

impl Pixels {
    #[expect(clippy::len_without_is_empty, reason = "it's only added up, to keep the cache small")]
    pub fn len(&self) -> usize {
        match self {
            Self::Rgba(bytes) | Self::Astc4x4(bytes) => bytes.len(),
        }
    }
}

/// Part of a bitmap, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BitmapPart {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// What a GPU draws for a widget, in the widget's own pixels, in order.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Shape {
    /// `stroke` is centred on the edge, as the rasteriser strokes it.
    Rect { area: Area, fill: Option<Paint>, stroke: Option<(Color, f32)>, radius: f32 },
    /// `shapes` drawn as one layer, then placed with `effect` about `area`.
    Group { area: Area, effect: Effect, shapes: Vec<Shape> },
    /// The soft copy of a rounded box, under the rect it belongs to.
    Shadow { area: Area, radius: f32, blur: f32, color: Color },
    /// Degrees, clockwise from 12 o'clock, with round caps.
    Arc { cx: f32, cy: f32, r: f32, from: f32, to: f32, width: f32, color: Color },
    /// A line through `points` (left to right) `width` wide, with round joins; `fill` paints down to
    /// `bottom` under it.
    Graph { points: Vec<(f32, f32)>, bottom: f32, width: f32, color: Color, fill: Option<Color> },
    /// `bitmap`, or only `part` of it, stretched over `area` as `filter` says. `clip` keeps only what's
    /// between two x positions.
    Bitmap {
        bitmap: Arc<Bitmap>,
        area: Area,
        radius: f32,
        filter: Filter,
        clip: Option<(f32, f32)>,
        /// Last, and none when missing, so shapes saved before it still read
        #[cfg_attr(feature = "serde", serde(default))]
        part: Option<BitmapPart>,
        /// Multiplies the bitmap's colours
        #[cfg_attr(feature = "serde", serde(default))]
        tint: Option<Color>,
    },
    /// An outline of quadratic curves (start, control, end), filled with the nonzero rule. A stroke
    /// comes as the outline of its stroke. `bounds` holds every curve; a gradient spreads over `area`.
    Path { curves: Arc<Vec<[f32; 6]>>, bounds: Area, area: Area, paint: Paint },
}

impl Shape {
    /// The same shape `by` times as big, about (0, 0). A script key effect draws in panel pixels on a
    /// layer smaller than the panel.
    pub fn scaled(self, by: f32) -> Self {
        let area = |Area { x, y, w, h }: Area| Area { x: x * by, y: y * by, w: w * by, h: h * by };
        match self {
            Self::Rect { area: at, fill, stroke, radius } => Self::Rect { area: area(at), fill, stroke: stroke.map(|(color, width)| (color, width * by)), radius: radius * by },
            Self::Group { area: at, effect, shapes } => Self::Group { area: area(at), effect, shapes: shapes.into_iter().map(|shape| shape.scaled(by)).collect() },
            Self::Shadow { area: at, radius, blur, color } => Self::Shadow { area: area(at), radius: radius * by, blur: blur * by, color },
            Self::Arc { cx, cy, r, from, to, width, color } => Self::Arc { cx: cx * by, cy: cy * by, r: r * by, from, to, width: width * by, color },
            Self::Graph { points, bottom, width, color, fill } => {
                Self::Graph { points: points.into_iter().map(|(x, y)| (x * by, y * by)).collect(), bottom: bottom * by, width: width * by, color, fill }
            }
            Self::Bitmap { bitmap, area: at, radius, filter, clip, part, tint } => {
                Self::Bitmap { bitmap, area: area(at), radius: radius * by, filter, clip: clip.map(|(left, right)| (left * by, right * by)), part, tint }
            }
            Self::Path { curves, bounds, area: at, paint } => {
                Self::Path { curves: Arc::new(curves.iter().map(|curve| curve.map(|value| value * by)).collect()), bounds: area(bounds), area: area(at), paint }
            }
        }
    }
}

/// The bitmaps a module's scenes reuse: text lines by what they show, images by resource and size.
#[derive(Default)]
pub struct SceneCache {
    text: HashMap<u64, Arc<Bitmap>>,
    images: HashMap<(ResourceRef, u32, u32), Arc<Bitmap>>,
    sheets: HashMap<Sheet, Arc<Bitmap>>,
    /// The bytes of new bitmaps in the scene being made. Its shapes hold them even once the cache starts
    /// over, so a limit on the cache isn't enough.
    made: usize,
}

impl SceneCache {
    /// For a live resource that changed, so the next scene decodes the new bytes.
    pub fn forget(&mut self, resource: &ResourceRef) {
        self.images.retain(|(cached, _, _), _| cached != resource);
        self.sheets.retain(|sheet, _| sheet.resource != *resource);
    }
}

/// Counts a new `w` by `h` bitmap, before it's made.
fn count_made(made: &mut usize, w: u32, h: u32) -> Result<()> {
    check_picture_size(w, h)?;
    let bytes = w as usize * h as usize * 4;
    ensure!(*made + bytes <= MAX_CACHED_BYTES, "its text and images have too many pixels to draw at once");
    *made += bytes;
    Ok(())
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
    cache.made = 0;
    shapes_of(commands, font, images, cache, read_resource, scrolls, now)
}

fn shapes_of(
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
                    if let Some((bitmap, left, top)) = text_bitmap(cache, &mut face, &line.text, at, laid.px, *color)? {
                        let area = Area { x: left, y: top, w: bitmap.width as f32, h: bitmap.height as f32 };
                        shapes.push(Shape::Bitmap { bitmap, part: None, area, radius: 0.0, filter: Filter::Linear, clip, tint: None });
                    }
                }
            }
            Command::Rect { area, fill, stroke, radius, shadow } => {
                if area.w > 0.0 && area.h > 0.0 {
                    let radius = radius.clamp(0.0, area.w.min(area.h) / 2.0);
                    if let Some(shadow) = shadow {
                        shapes.push(Shape::Shadow { area: shadow.moved(*area), radius, blur: shadow.blur, color: shadow.color });
                    }
                    shapes.push(Shape::Rect { area: *area, fill: fill.clone(), stroke: *stroke, radius });
                }
            }
            Command::Bar { fraction, area, color } => {
                if area.w > 0.0 && area.h > 0.0 {
                    let radius = area.h / 2.0;
                    shapes.push(Shape::Rect { area: *area, fill: Some(color.with_alpha_scaled(64).into()), stroke: None, radius: radius.min(area.w / 2.0) });
                    let filled = Area { w: area.w * fraction.clamp(0.0, 1.0), ..*area };
                    if filled.w > 0.0 {
                        shapes.push(Shape::Rect { area: filled, fill: Some((*color).into()), stroke: None, radius: radius.min(filled.w / 2.0) });
                    }
                }
            }
            Command::Graph { values, area, color, fill, min, max } => {
                if let Some(points) = graph_points(values, *area, *min, *max) {
                    shapes.push(Shape::Graph { points, bottom: area.y + area.h, width: 2.0, color: *color, fill: *fill });
                }
            }
            Command::Image { resource, area, radius, filter, tint } => {
                if let Some(bitmap) = image_bitmap(cache, images, resource, *area, read_resource)? {
                    shapes.push(Shape::Bitmap { bitmap, part: None, area: *area, radius: *radius, filter: *filter, clip: None, tint: *tint });
                }
            }
            Command::Sprite { sheet, index, area, radius, filter, tint } if sheet.slot.is_some() => {
                if let Some(bitmap) = image_bitmap(cache, images, &sheet.resource, *area, read_resource)? {
                    let (x, y) = sheet.cell_at(*index);
                    let part = BitmapPart { x, y, w: sheet.cell.0, h: sheet.cell.1 };
                    shapes.push(Shape::Bitmap { bitmap, part: Some(part), area: *area, radius: *radius, filter: *filter, clip: None, tint: *tint });
                }
            }
            Command::Sprite { sheet, index, area, radius, filter, tint } => {
                if let Some(bitmap) = sheet_bitmap(cache, images, sheet, read_resource)? {
                    let part = padded_cell(sheet, *index);
                    shapes.push(Shape::Bitmap { bitmap, part: Some(part), area: *area, radius: *radius, filter: *filter, clip: None, tint: *tint });
                }
            }
            Command::Arc { cx, cy, r, from, to, width, color } => {
                shapes.push(Shape::Arc { cx: *cx, cy: *cy, r: *r, from: *from, to: *to, width: *width, color: *color });
            }
            Command::Group { area, effect, commands } => {
                let shapes_in = shapes_of(commands, font, images, cache, read_resource, scrolls, now)?;
                shapes.push(Shape::Group { area: *area, effect: *effect, shapes: shapes_in });
            }
            Command::Path { path, area, fill, stroke } => {
                let placed = path.placed(*area)?;
                if let Some(fill) = fill {
                    shapes.extend(path_shape(&placed, *area, fill.clone()));
                }
                if let Some((color, width)) = stroke {
                    let style = kurbo::Stroke::new(f64::from(*width)).with_join(Join::Round).with_caps(Cap::Round);
                    let outline = kurbo::stroke(placed.iter(), &style, &StrokeOpts::default(), PATH_TOLERANCE);
                    shapes.extend(path_shape(&outline, *area, (*color).into()));
                }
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
    cache: &mut SceneCache,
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
    if let Some(bitmap) = cache.text.get(&key) {
        return Ok(Some((Arc::clone(bitmap), whole_x + left as f32, whole_y + top as f32)));
    }
    let (w, h) = ((right - left) as u32, (bottom - top) as u32);
    count_made(&mut cache.made, w, h)?;
    let mut pixmap = new_picture(w, h)?;
    draw_line(&mut pixmap, face, line, (fraction.0 - left as f32, fraction.1 - top as f32), px, color, None);
    if cache.text.len() >= MAX_CACHED_TEXT {
        cache.text.clear();
    }
    let bitmap = Arc::new(Bitmap { key, width: w, height: h, pixels: Pixels::Rgba(pixmap.take()) });
    keep(&mut cache.text, key, &bitmap);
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
    cache: &mut SceneCache,
    images: &mut ResourceCache,
    resource: &ResourceRef,
    area: Area,
    read_resource: ReadResource,
) -> Result<Option<Arc<Bitmap>>> {
    let size = (area.w.round().max(1.0) as u32, area.h.round().max(1.0) as u32);
    let decoded = images.get(resource, read_resource)?;
    let Some(image) = decoded else { return Ok(None) };
    let cache_key = match image {
        Image::Raster(_) | Image::Astc { .. } => (resource.clone(), 0, 0),
        Image::Vector(_) => (resource.clone(), size.0, size.1),
    };
    if let Some(bitmap) = cache.images.get(&cache_key) {
        return Ok(Some(Arc::clone(bitmap)));
    }
    let pixmap = match image {
        Image::Astc { width, height, blocks } => {
            static UNPACKED: AtomicU64 = AtomicU64::new(0);
            let key = key_of(("astc", UNPACKED.fetch_add(1, Ordering::Relaxed)));
            let bitmap = Arc::new(Bitmap { key, width: *width, height: *height, pixels: Pixels::Astc4x4(blocks.clone()) });
            keep(&mut cache.images, cache_key, &bitmap);
            return Ok(Some(bitmap));
        }
        Image::Raster(pixmap) => {
            count_made(&mut cache.made, pixmap.width(), pixmap.height())?;
            pixmap.clone()
        }
        Image::Vector(svg) => {
            count_made(&mut cache.made, size.0, size.1)?;
            let mut pixmap = new_picture(size.0, size.1)?;
            let (width, height) = svg.size();
            let scale = Transform::from_scale(size.0 as f32 / width, size.1 as f32 / height);
            svg.draw(scale, &mut pixmap).with_context(|| format!("drawing {resource}"))?;
            pixmap
        }
    };
    // Each decode is new pixels, even of the same resource (a live one that changed)
    static DECODED: AtomicU64 = AtomicU64::new(0);
    let key = key_of(("image", DECODED.fetch_add(1, Ordering::Relaxed)));
    let bitmap = Arc::new(Bitmap { key, width: pixmap.width(), height: pixmap.height(), pixels: Pixels::Rgba(pixmap.take()) });
    keep(&mut cache.images, cache_key, &bitmap);
    Ok(Some(bitmap))
}

/// A copy of each cell's edge goes around it in a sheet's bitmap, so filtering a cell reads its own
/// edge instead of the next cell.
const CELL_PADDING: u32 = 1;

/// Where cell `index` is in its sheet's padded bitmap.
fn padded_cell(sheet: &Sheet, index: u32) -> BitmapPart {
    let (column, row) = sheet.place_of(index);
    let (w, h) = sheet.cell;
    let (step_x, step_y) = (w + 2 * CELL_PADDING, h + 2 * CELL_PADDING);
    BitmapPart { x: column * step_x + CELL_PADDING, y: row * step_y + CELL_PADDING, w, h }
}

/// `rgba`, a `sheet` of premultiplied pixels, with a copy of each cell's edge around it.
fn padded(rgba: &[u8], sheet: &Sheet) -> (u32, u32, Vec<u8>) {
    let (w, h) = sheet.cell;
    let (step_x, step_y) = (w + 2 * CELL_PADDING, h + 2 * CELL_PADDING);
    let (width, height) = (sheet.columns * step_x, sheet.rows * step_y);
    let source_width = sheet.size().0 as usize;
    let within = |at: u32, step: u32, size: u32| (at / step * size) + (at % step).saturating_sub(CELL_PADDING).min(size - 1);
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let from_y = within(y, step_y, h) as usize;
        for x in 0..width {
            let from = (from_y * source_width + within(x, step_x, w) as usize) * 4;
            out.extend_from_slice(&rgba[from..from + 4]);
        }
    }
    (width, height, out)
}

/// `sheet`'s padded bitmap, made once.
fn sheet_bitmap(cache: &mut SceneCache, images: &mut ResourceCache, sheet: &Sheet, read_resource: ReadResource) -> Result<Option<Arc<Bitmap>>> {
    if let Some(bitmap) = cache.sheets.get(sheet) {
        return Ok(Some(Arc::clone(bitmap)));
    }
    let Some(pixels) = sheet_pixels(images, sheet, read_resource)? else { return Ok(None) };
    let (width, height, rgba) = padded(pixels.data(), sheet);
    count_made(&mut cache.made, width, height)?;
    let key = key_of(("sheet", sheet, &rgba));
    let bitmap = Arc::new(Bitmap { key, width, height, pixels: Pixels::Rgba(rgba) });
    keep(&mut cache.sheets, sheet.clone(), &bitmap);
    Ok(Some(bitmap))
}

/// Adds `bitmap` to `cache`, which starts over if it would hold too much.
fn keep<K: Eq + Hash>(cache: &mut HashMap<K, Arc<Bitmap>>, key: K, bitmap: &Arc<Bitmap>) {
    let held: usize = cache.values().map(|held| held.pixels.len()).sum();
    if held + bitmap.pixels.len() > MAX_CACHED_BYTES {
        cache.clear();
    }
    cache.insert(key, Arc::clone(bitmap));
}

/// `path` as a filled outline of quadratic curves; `None` when it has none.
fn path_shape(path: &BezPath, area: Area, paint: Paint) -> Option<Shape> {
    let curves = quadratics(path);
    let (mut left, mut top, mut right, mut bottom) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for curve in &curves {
        for [x, y] in curve.as_chunks::<2>().0 {
            left = left.min(*x);
            right = right.max(*x);
            top = top.min(*y);
            bottom = bottom.max(*y);
        }
    }
    (!curves.is_empty()).then(|| Shape::Path { curves: Arc::new(curves), bounds: Area { x: left, y: top, w: right - left, h: bottom - top }, area, paint })
}

/// Every segment of `path` as a quadratic curve, each subpath closed as filling closes it: a line is a
/// curve with its control at its middle, and a cubic is split into quadratics.
pub(crate) fn quadratics(path: &BezPath) -> Vec<[f32; 6]> {
    let mut curves = Vec::new();
    let mut push = |from: Point, control: Point, to: Point| {
        curves.push([from.x as f32, from.y as f32, control.x as f32, control.y as f32, to.x as f32, to.y as f32]);
    };
    let line = |from: Point, to: Point, push: &mut dyn FnMut(Point, Point, Point)| {
        if from != to {
            push(from, from.midpoint(to), to);
        }
    };
    let (mut start, mut at) = (Point::ZERO, Point::ZERO);
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(p) => {
                line(at, start, &mut push);
                (start, at) = (p, p);
            }
            PathEl::LineTo(p) => {
                line(at, p, &mut push);
                at = p;
            }
            PathEl::QuadTo(c, p) => {
                push(at, c, p);
                at = p;
            }
            PathEl::CurveTo(a, b, p) => {
                for (_, _, quad) in CubicBez::new(at, a, b, p).to_quads(PATH_TOLERANCE) {
                    push(quad.p0, quad.p1, quad.p2);
                }
                at = p;
            }
            PathEl::ClosePath => {
                line(at, start, &mut push);
                at = start;
            }
        }
    }
    line(at, start, &mut push);
    curves
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_luau::LiveName;

    #[test]
    fn padding_copies_each_cells_own_edge() {
        let sheet = Sheet { resource: ResourceRef::Live(LiveName::parse("sheet").unwrap()), cell: (2, 1), columns: 2, rows: 2, slot: None };
        // Following each pixel's first byte: cells (1, 2) and (3, 4) on top, (9, 10) and (11, 12) below.
        let rgba: Vec<u8> = [1, 2, 3, 4, 9, 10, 11, 12].into_iter().flat_map(|v| [v, 0, 0, 0]).collect();
        let (width, height, padded) = padded(&rgba, &sheet);
        assert_eq!((width, height), (8, 6));
        let firsts: Vec<u8> = padded.as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect();
        assert_eq!(
            firsts,
            [
                [1, 1, 2, 2, 3, 3, 4, 4],
                [1, 1, 2, 2, 3, 3, 4, 4],
                [1, 1, 2, 2, 3, 3, 4, 4],
                [9, 9, 10, 10, 11, 11, 12, 12],
                [9, 9, 10, 10, 11, 11, 12, 12],
                [9, 9, 10, 10, 11, 11, 12, 12],
            ]
            .concat()
        );
        assert_eq!(padded_cell(&sheet, 3), BitmapPart { x: 5, y: 4, w: 2, h: 1 });
    }

    #[test]
    fn a_scaled_shape_has_every_place_and_width_scaled_and_keeps_its_colours() {
        let area = Area { x: 10.0, y: 20.0, w: 40.0, h: 8.0 };
        let half = Area { x: 5.0, y: 10.0, w: 20.0, h: 4.0 };
        let rect = Shape::Rect { area, fill: Some(Paint::Solid(Color::WHITE)), stroke: Some((Color::WHITE, 2.0)), radius: 4.0 };
        assert_eq!(rect.scaled(0.5), Shape::Rect { area: half, fill: Some(Paint::Solid(Color::WHITE)), stroke: Some((Color::WHITE, 1.0)), radius: 2.0 });
        let path = Shape::Path { curves: Arc::new(vec![[0.0, 2.0, 4.0, 6.0, 8.0, 10.0]]), bounds: area, area, paint: Paint::Radial { colors: vec![Color::WHITE] } };
        let Shape::Path { curves, bounds, area: placed, .. } = path.scaled(0.5) else { unreachable!() };
        assert_eq!((curves.as_slice(), bounds, placed), (&[[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]][..], half, half));
        let group = Shape::Group { area, effect: Effect { alpha: 0.5, rotate: 30.0, scale: 2.0, clip: true }, shapes: vec![Shape::Arc { cx: 4.0, cy: 6.0, r: 8.0, from: 0.0, to: 90.0, width: 2.0, color: Color::WHITE }] };
        let Shape::Group { area: placed, effect, shapes } = group.scaled(0.5) else { unreachable!() };
        assert_eq!((placed, effect.scale, effect.rotate), (half, 2.0, 30.0), "the effect is about the group's own centre, so it stays");
        assert_eq!(shapes, [Shape::Arc { cx: 2.0, cy: 3.0, r: 4.0, from: 0.0, to: 90.0, width: 1.0, color: Color::WHITE }]);
    }
}
