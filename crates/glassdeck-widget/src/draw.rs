//! What a module's `draw` asked for, and the rasteriser that turns it into a tile.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail, ensure};
use fontdue::{Font, FontSettings, Metrics};
use glassdeck_package::Resource;
use glassdeck_luau::ResourceRef;
use kurbo::{Affine, BezPath, PathEl};
use resvg::tiny_skia::{
    self, FillRule, GradientStop, IntRect, LineCap, LineJoin, LinearGradient, Mask, Paint as SkiaPaint, Path, PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient,
    SpreadMode, Stroke, Transform,
};

use crate::path::{MAX_REACH, is_within_reach, without_extra_turns};
use crate::sprite::Sheet;
use crate::svg::Svg;
use crate::text::{self, Fit, Scrolls};

mod scene;
pub use scene::{Bitmap, BitmapPart, Filter, Pixels, SceneCache, Shape, scene};

/// Text keeps the key labels' shadow, so it reads over any wallpaper or effect.
const SHADOW_OFFSET: f32 = 2.0;
const SHADOW_ALPHA: u8 = 170;
/// Bezier handle length for a quarter circle.
const KAPPA: f32 = 0.552_284_8;
const ARC_STEP_DEGREES: f32 = 3.0;
/// How closely curves are followed when a stroke is outlined or a cubic split, in pixels.
const PATH_TOLERANCE: f64 = 0.1;
/// Glyphs kept per module before the cache starts over; text fitted to a width can ask for many sizes.
const MAX_CACHED_GLYPHS: usize = 2048;
/// The biggest text, in pixels. The whole panel is 1080 high.
pub const MAX_TEXT_PX: f32 = 512.0;
/// The most pixels a text line or an image can have: 8 panels of them, or 64 MB.
const MAX_PICTURE_PIXELS: u64 = 8 * 1920 * 1080;
/// A cache of pixels starts over once it would hold more than this.
const MAX_CACHED_BYTES: usize = 64 * 1024 * 1024;

/// A widget picks its pictures' sizes, and running out of memory would stop every widget.
pub(crate) fn check_picture_size(w: u32, h: u32) -> Result<()> {
    ensure!(u64::from(w) * u64::from(h) <= MAX_PICTURE_PIXELS, "{w}x{h} is too big to draw");
    Ok(())
}

fn new_picture(w: u32, h: u32) -> Result<Pixmap> {
    check_picture_size(w, h)?;
    Pixmap::new(w, h).context("there's nothing to draw")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Color = Color { r: 255, g: 255, b: 255, a: 255 };

    /// `#rrggbb` or `#rrggbbaa`.
    pub fn parse(text: &str) -> Result<Self> {
        let hex = text.strip_prefix('#').filter(|h| h.is_ascii() && (h.len() == 6 || h.len() == 8));
        let hex = hex.with_context(|| format!("color {text:?} is not #rrggbb or #rrggbbaa"))?;
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).with_context(|| format!("color {text:?} is not hex"));
        let a = if hex.len() == 8 { byte(6)? } else { 255 };
        Ok(Self { r: byte(0)?, g: byte(2)?, b: byte(4)?, a })
    }

    fn with_alpha_scaled(self, by: u8) -> Self {
        Self { a: (self.a as u32 * by as u32 / 255) as u8, ..self }
    }

    fn paint(self) -> SkiaPaint<'static> {
        let mut paint = SkiaPaint::default();
        paint.set_color_rgba8(self.r, self.g, self.b, self.a);
        paint.anti_alias = true;
        paint
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    pub fn parse(text: &str) -> Result<Self> {
        Ok(match text {
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            other => bail!("align {other:?} is not left, center or right"),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A soft shadow under a rect: its colour, how many pixels its edge fades over, and how far it's moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub blur: f32,
    pub offset: (f32, f32),
}

impl Shadow {
    /// How much of the shadow covers a point `distance` pixels outside its box (negative inside): a
    /// smooth step across `blur` pixels centred on the edge. The rasteriser and a GPU share it.
    pub fn coverage(distance: f32, blur: f32) -> f32 {
        if blur <= 0.0 {
            return (0.5 - distance).clamp(0.0, 1.0);
        }
        let t = (0.5 - distance / blur).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// The box the shadow is the soft copy of, for a rect over `area`.
    pub fn moved(&self, area: Area) -> Area {
        Area { x: area.x + self.offset.0, y: area.y + self.offset.1, ..area }
    }
}

/// What a group does to what's drawn in it, as one layer: fades it, turns it `rotate` degrees
/// clockwise and scales it about its box's centre, and with `clip` keeps only what's in its box.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Effect {
    pub alpha: f32,
    pub rotate: f32,
    pub scale: f32,
    pub clip: bool,
}

impl Effect {
    /// Where a point of the layer lands, turning and scaling about the centre of `area`.
    pub fn place(&self, area: Area, (x, y): (f32, f32)) -> (f32, f32) {
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        let (sin, cos) = self.rotate.to_radians().sin_cos();
        let (dx, dy) = ((x - cx) * self.scale, (y - cy) * self.scale);
        (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
    }

    fn skia_transform(&self, area: Area) -> Transform {
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        Transform::from_translate(cx, cy).pre_rotate(self.rotate).pre_scale(self.scale, self.scale).pre_translate(-cx, -cy)
    }
}

/// How far a point is outside a rounded box (negative inside).
fn round_box_distance((px, py): (f32, f32), area: Area, radius: f32) -> f32 {
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let (qx, qy) = ((px - cx).abs() - area.w / 2.0 + radius, (py - cy).abs() - area.h / 2.0 + radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// Samples in a gradient's ramp, for a GPU to look colours up in.
pub const RAMP_SAMPLES: usize = 256;

/// What fills a shape: one colour, or colours spread evenly across the shape's box.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Paint {
    Solid(Color),
    /// Along `angle` degrees as in CSS: 0 is to the top, 90 to the right
    Linear { colors: Vec<Color>, angle: f32 },
    /// From the box's centre out to its corners
    Radial { colors: Vec<Color> },
}

impl From<Color> for Paint {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

/// Where a gradient runs across a box, which the rasteriser and a GPU both draw it from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spread {
    Linear { from: (f32, f32), to: (f32, f32) },
    Radial { centre: (f32, f32), radius: f32 },
}

impl Paint {
    /// Its colours and where they spread over `area`; `None` for a solid colour.
    pub fn spread(&self, area: Area) -> Option<(&[Color], Spread)> {
        let centre = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        match self {
            Self::Solid(_) => None,
            Self::Linear { colors, angle } => {
                // CSS's gradient line: through the centre, long enough that the corners get the end colours
                let (dx, dy) = (angle.to_radians().sin(), -angle.to_radians().cos());
                let half = (area.w * dx.abs() + area.h * dy.abs()) / 2.0;
                let from = (centre.0 - dx * half, centre.1 - dy * half);
                let to = (centre.0 + dx * half, centre.1 + dy * half);
                Some((colors, Spread::Linear { from, to }))
            }
            Self::Radial { colors } => Some((colors, Spread::Radial { centre, radius: (area.w / 2.0).hypot(area.h / 2.0) })),
        }
    }

    /// The gradient as `RAMP_SAMPLES` premultiplied RGBA samples, its colours mixed as the rasteriser
    /// mixes them: unpremultiplied, then premultiplied.
    pub fn ramp(colors: &[Color]) -> Vec<u8> {
        let last = colors.len().saturating_sub(1).max(1) as f32;
        (0..RAMP_SAMPLES)
            .flat_map(|i| {
                let at = i as f32 / (RAMP_SAMPLES - 1) as f32 * last;
                let (low, t) = ((at.floor() as usize).min(colors.len() - 1), at.fract());
                let (a, b) = (colors[low], colors[(low + 1).min(colors.len() - 1)]);
                let mix = |x: u8, y: u8| f32::from(x) + (f32::from(y) - f32::from(x)) * t;
                let alpha = mix(a.a, b.a) / 255.0;
                [mix(a.r, b.r) * alpha, mix(a.g, b.g) * alpha, mix(a.b, b.b) * alpha, alpha * 255.0].map(|c| c.round().clamp(0.0, 255.0) as u8)
            })
            .collect()
    }

    /// The rasteriser's paint for this over `area`.
    fn skia(&self, area: Area) -> SkiaPaint<'static> {
        let Some((colors, spread)) = self.spread(area) else {
            let Self::Solid(color) = self else { unreachable!("only a solid paint has no spread") };
            return color.paint();
        };
        let last = (colors.len() - 1).max(1) as f32;
        let stops: Vec<GradientStop> =
            colors.iter().enumerate().map(|(i, c)| GradientStop::new(i as f32 / last, tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a))).collect();
        let shader = match spread {
            Spread::Linear { from, to } => {
                LinearGradient::new(Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1), stops, SpreadMode::Pad, Transform::identity())
            }
            Spread::Radial { centre, radius } => {
                let at = Point::from_xy(centre.0, centre.1);
                RadialGradient::new(at, 0.0, at, radius, stops, SpreadMode::Pad, Transform::identity())
            }
        };
        let mut paint = SkiaPaint { anti_alias: true, ..SkiaPaint::default() };
        match shader {
            Some(shader) => paint.shader = shader,
            None => paint.set_color_rgba8(colors[0].r, colors[0].g, colors[0].b, colors[0].a),
        }
        paint
    }
}

/// What `ui:path` draws: a path, shared with the script that built it, and the box of its own
/// coordinates that's fitted to where it's drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorPath {
    pub path: Arc<BezPath>,
    /// x, y, width and height; without one, the path's coordinates are the box's own pixels
    pub viewbox: Option<[f64; 4]>,
}

impl VectorPath {
    pub fn new(path: Arc<BezPath>, viewbox: Option<[f64; 4]>) -> Result<Self> {
        if let Some([_, _, w, h]) = viewbox
            && !(w > 0.0 && h > 0.0)
        {
            bail!("a viewbox needs a width and height above 0");
        }
        Ok(Self { path, viewbox })
    }

    /// From SVG path data, as `path.svg` reads it.
    pub fn from_svg(data: &str, viewbox: Option<[f64; 4]>) -> Result<Self> {
        let path = BezPath::from_svg(data).map_err(|e| anyhow!("that isn't SVG path data: {e}"))?;
        Self::new(Arc::new(path), viewbox)
    }

    /// How big it wants to be in a layout: its viewbox's size, or without one, out to its far edges.
    pub fn natural_size(&self) -> (f32, f32) {
        match self.viewbox {
            Some([_, _, w, h]) => (w as f32, h as f32),
            None if self.path.elements().is_empty() => (0.0, 0.0),
            None => {
                let bounds = kurbo::Shape::bounding_box(&*self.path);
                (bounds.x1.max(0.0) as f32, bounds.y1.max(0.0) as f32)
            }
        }
    }

    /// The path in the widget's pixels, fitted over `area`. An error if that makes it reach too far.
    pub fn placed(&self, area: Area) -> Result<BezPath> {
        let to_area = match self.viewbox {
            Some([x, y, w, h]) => {
                let (sx, sy) = (f64::from(area.w) / w, f64::from(area.h) / h);
                Affine::new([sx, 0.0, 0.0, sy, f64::from(area.x) - x * sx, f64::from(area.y) - y * sy])
            }
            None => Affine::translate((f64::from(area.x), f64::from(area.y))),
        };
        let placed = to_area * &*self.path;
        ensure!(is_within_reach(&placed), "a path drawn at {}x{} goes past {MAX_REACH} pixels", area.w, area.h);
        Ok(placed)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// `fit` given: aligned within its width, overflowing as it says. Otherwise aligned at `x`. `font`: a
    /// keyboard resource, or the built-in font when `None`.
    Text { text: String, x: f32, y: f32, size: f32, color: Color, align: Align, fit: Option<Fit>, font: Option<Resource> },
    Rect { area: Area, fill: Option<Paint>, stroke: Option<(Color, f32)>, radius: f32, shadow: Option<Shadow> },
    Bar { fraction: f32, area: Area, color: Color },
    /// `fill` paints the area under the line.
    Graph { values: Vec<f32>, area: Area, color: Color, fill: Option<Color>, min: Option<f32>, max: Option<f32> },
    /// `radius` rounds the image's corners. `tint` multiplies its colours.
    Image { resource: ResourceRef, area: Area, radius: f32, filter: Filter, tint: Option<Color> },
    /// Cell `index` of `sheet`, counting from 0, stretched over `area` like an image.
    Sprite { sheet: Sheet, index: u32, area: Area, radius: f32, filter: Filter, tint: Option<Color> },
    /// Degrees, clockwise from 12 o'clock.
    Arc { cx: f32, cy: f32, r: f32, from: f32, to: f32, width: f32, color: Color },
    /// Filled with the nonzero rule; the stroke has round joins and caps, `width` in pixels.
    Path { path: Arc<VectorPath>, area: Area, fill: Option<Paint>, stroke: Option<(Color, f32)> },
    /// `commands` drawn as one layer, then placed with `effect` about `area`.
    Group { area: Area, effect: Effect, commands: Vec<Command> },
}

impl Command {
    /// The same drawing, `by` further right and down.
    pub fn translated(self, (dx, dy): (f32, f32)) -> Self {
        let moved = |area: Area| Area { x: area.x + dx, y: area.y + dy, ..area };
        match self {
            Self::Text { text, x, y, size, color, align, fit, font } => Self::Text { text, x: x + dx, y: y + dy, size, color, align, fit, font },
            Self::Rect { area, fill, stroke, radius, shadow } => Self::Rect { area: moved(area), fill, stroke, radius, shadow },
            Self::Bar { fraction, area, color } => Self::Bar { fraction, area: moved(area), color },
            Self::Graph { values, area, color, fill, min, max } => Self::Graph { values, area: moved(area), color, fill, min, max },
            Self::Image { resource, area, radius, filter, tint } => Self::Image { resource, area: moved(area), radius, filter, tint },
            Self::Sprite { sheet, index, area, radius, filter, tint } => Self::Sprite { sheet, index, area: moved(area), radius, filter, tint },
            Self::Arc { cx, cy, r, from, to, width, color } => Self::Arc { cx: cx + dx, cy: cy + dy, r, from, to, width, color },
            Self::Path { path, area, fill, stroke } => Self::Path { path, area: moved(area), fill, stroke },
            Self::Group { area, effect, commands } => Self::Group { area: moved(area), effect, commands: commands.into_iter().map(|c| c.translated((dx, dy))).collect() },
        }
    }
}

/// What layout needs to know about text and images before they're drawn, from the fonts and pictures
/// the drawing will use.
pub trait Measure {
    /// How wide `text` is in `font` (the built-in one for `None`) at `px`.
    fn text_width(&mut self, font: Option<&Resource>, text: &str, px: f32) -> Result<f32>;
    /// How tall one line of text is at `px`, from its top to the bottom of its descenders.
    fn line_height(&mut self, font: Option<&Resource>, px: f32) -> Result<f32>;
    /// An image's own size; `None` while a live resource hasn't arrived.
    fn image_size(&mut self, resource: &ResourceRef) -> Result<Option<(f32, f32)>>;
}

/// Measures with the module's fonts and pictures, through the cache drawing fills anyway.
pub struct Measurer<'a, 'r> {
    pub font: &'a Font,
    pub images: &'a mut ResourceCache,
    pub read: ReadResource<'r>,
}

impl Measure for Measurer<'_, '_> {
    fn text_width(&mut self, font: Option<&Resource>, text: &str, px: f32) -> Result<f32> {
        let (font, _) = self.images.text_font(font, self.font, self.read)?;
        Ok(text.chars().map(|c| font.metrics(c, px).advance_width).sum())
    }

    fn line_height(&mut self, font: Option<&Resource>, px: f32) -> Result<f32> {
        let (font, _) = self.images.text_font(font, self.font, self.read)?;
        Ok(font.horizontal_line_metrics(px).map_or(px * 1.2, |m| m.ascent - m.descent))
    }

    fn image_size(&mut self, resource: &ResourceRef) -> Result<Option<(f32, f32)>> {
        Ok(self.images.get(resource, self.read)?.map(|image| match image {
            Image::Raster(pixmap) => (pixmap.width() as f32, pixmap.height() as f32),
            Image::Vector(svg) => svg.size(),
            Image::Astc { width, height, .. } => (*width as f32, *height as f32),
        }))
    }
}

enum Image {
    Raster(Pixmap),
    Vector(Box<Svg>),
    /// A board's picture: ASTC 4x4 blocks of premultiplied RGBA, which only the GPU draws
    Astc { width: u32, height: u32, blocks: Vec<u8> },
}

/// The start of a zstd frame, which a board's pictures are in
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

const ASTC_BLOCK_BYTES: usize = 16;

/// A board's picture, unpacked. Its header is checked before its blocks are unpacked, since a few bytes of zstd can unpack to gigabytes.
fn astc(bytes: &[u8], resource: &ResourceRef) -> Result<Image> {
    use std::io::Read;
    let mut unpacked = zstd::stream::Decoder::new(bytes).with_context(|| format!("unpacking {resource}"))?;
    let mut header = [0u8; glassdeck_astc::HEADER_BYTES];
    unpacked.read_exact(&mut header).with_context(|| format!("unpacking {resource}"))?;
    let header = glassdeck_astc::AstcHeader::parse(&header).with_context(|| format!("reading {resource}"))?;
    ensure!(header.block == glassdeck_astc::Block::FOUR, "{resource} isn't in 4x4 ASTC blocks");
    let (width, height) = (header.width, header.height);
    check_picture_size(width, height).with_context(|| format!("reading {resource}"))?;
    let (across, down) = header.block.count(width, height);
    let expected = across as usize * down as usize * ASTC_BLOCK_BYTES;
    let mut blocks = Vec::new();
    unpacked.take(expected as u64 + 1).read_to_end(&mut blocks).with_context(|| format!("unpacking {resource}"))?;
    ensure!(blocks.len() <= expected, "{resource} has more after its {width}x{height} picture");
    let image = glassdeck_astc::AstcImage::new(header.block, width, height, blocks).with_context(|| format!("reading {resource}"))?;
    Ok(Image::Astc { width, height, blocks: image.blocks().to_vec() })
}

/// A picture's size from the start of its bytes: a PNG's header, or a board's ASTC header.
pub fn picture_size(bytes: &[u8]) -> Result<(u32, u32)> {
    if let Some(size) = glassdeck_package::png_size(bytes) {
        return Ok(size);
    }
    ensure!(bytes.starts_with(&ZSTD_MAGIC), "it isn't a PNG, or a board's picture");
    let mut header = [0u8; glassdeck_astc::HEADER_BYTES];
    let mut unpacked = zstd::stream::Decoder::new(bytes).context("unpacking its header")?;
    std::io::Read::read_exact(&mut unpacked, &mut header).context("unpacking its header")?;
    let header = glassdeck_astc::AstcHeader::parse(&header)?;
    Ok((header.width, header.height))
}

/// The decoded sheet, if it's there yet, after checking it's the size `sprite.auto` read from its header.
fn sheet_pixels<'a>(images: &'a mut ResourceCache, sheet: &Sheet, read_resource: ReadResource) -> Result<Option<&'a Pixmap>> {
    match images.get(&sheet.resource, read_resource)? {
        None => Ok(None),
        Some(Image::Raster(pixels)) => {
            let (width, height) = sheet.size();
            ensure!(
                (pixels.width(), pixels.height()) == (width, height),
                "{} decodes as {}x{}, but its header said {width}x{height}",
                sheet.resource,
                pixels.width(),
                pixels.height()
            );
            Ok(Some(pixels))
        }
        Some(Image::Vector(_)) => bail!("{} isn't a PNG", sheet.resource),
        Some(Image::Astc { .. }) => bail!("{} is ASTC, which only the GPU draws", sheet.resource),
    }
}

/// tiny-skia has no `Pixel`, so the CPU draws it as `Nearest`.
fn cpu_quality(filter: Filter) -> tiny_skia::FilterQuality {
    match filter {
        Filter::Linear => tiny_skia::FilterQuality::Bilinear,
        Filter::Nearest | Filter::Pixel => tiny_skia::FilterQuality::Nearest,
    }
}

/// Cell `index` of `sheet`, on its own, so drawing it smoothly can't reach into the cells around it.
fn sheet_cell(images: &mut ResourceCache, sheet: &Sheet, index: u32, read_resource: ReadResource) -> Result<Option<Pixmap>> {
    let Some(pixels) = sheet_pixels(images, sheet, read_resource)? else { return Ok(None) };
    let (x, y) = sheet.cell_at(index);
    let (w, h) = sheet.cell;
    let cell = IntRect::from_xywh(x as i32, y as i32, w, h).context("a cell outside its sheet")?;
    Ok(Some(pixels.clone_rect(cell).context("a cell outside its sheet")?))
}

impl Image {
    fn pixel_bytes(&self) -> usize {
        match self {
            Self::Raster(pixmap) => pixmap.data().len(),
            Self::Vector(_) => 0,
            Self::Astc { blocks, .. } => blocks.len(),
        }
    }
}

/// Reads a resource's bytes; `None` for a live resource the host half hasn't sent yet.
pub type ReadResource<'a> = &'a dyn Fn(&ResourceRef) -> Result<Option<Vec<u8>>>;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A module's images, fonts and rasterised glyphs, made on first use.
pub struct ResourceCache {
    decoded: HashMap<ResourceRef, Image>,
    fonts: HashMap<Resource, Font>,
    glyphs: GlyphCache,
}

impl ResourceCache {
    pub fn new() -> Self {
        Self { decoded: HashMap::new(), fonts: HashMap::new(), glyphs: GlyphCache::default() }
    }

    /// The font a text command draws with (its own, else `default`), and the glyph cache to draw from.
    fn text_font<'a>(&'a mut self, chosen: Option<&Resource>, default: &'a Font, read: ReadResource) -> Result<(&'a Font, &'a mut GlyphCache)> {
        let Some(resource) = chosen else { return Ok((default, &mut self.glyphs)) };
        if !self.fonts.contains_key(resource) {
            let packaged = ResourceRef::Packaged(resource.clone());
            let bytes = read(&packaged)?.with_context(|| format!("{resource} has no bytes"))?;
            let font = Font::from_bytes(bytes, FontSettings::default()).map_err(|e| anyhow!("parsing {resource} as a font: {e}"))?;
            self.fonts.insert(resource.clone(), font);
        }
        Ok((&self.fonts[resource], &mut self.glyphs))
    }

    /// For a live resource that changed, so the next draw decodes the new bytes.
    pub fn forget(&mut self, resource: &ResourceRef) {
        self.decoded.remove(resource);
    }

    fn get(&mut self, resource: &ResourceRef, read: ReadResource) -> Result<Option<&Image>> {
        if !self.decoded.contains_key(resource) {
            let Some(bytes) = read(resource)? else { return Ok(None) };
            let image = match resource {
                ResourceRef::Live(_) if bytes.starts_with(PNG_SIGNATURE) => raster(&bytes, resource)?,
                ResourceRef::Live(_) => bail!("{resource} isn't a PNG"),
                ResourceRef::Packaged(packaged) => {
                    match packaged.name.as_str().rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).as_deref() {
                        Some("png") if bytes.starts_with(&ZSTD_MAGIC) => astc(&bytes, resource)?,
                        Some("png") => raster(&bytes, resource)?,
                        Some("svg") => Image::Vector(Box::new(Svg::read(&bytes).with_context(|| format!("reading {resource}"))?)),
                        _ => bail!("{resource} is not a .png or .svg"),
                    }
                }
            };
            let held: usize = self.decoded.values().map(Image::pixel_bytes).sum();
            if held + image.pixel_bytes() > MAX_CACHED_BYTES {
                self.decoded.clear();
            }
            self.decoded.insert(resource.clone(), image);
        }
        Ok(self.decoded.get(resource))
    }
}

/// Rasterised glyphs by font, character and pixel size, so unchanged text isn't rasterised again.
#[derive(Default)]
struct GlyphCache {
    glyphs: HashMap<(Option<Resource>, char, u32), (Metrics, Vec<u8>)>,
    bytes: usize,
}

impl GlyphCache {
    fn glyph(&mut self, font: &Font, which: Option<&Resource>, c: char, px: f32) -> &(Metrics, Vec<u8>) {
        let key = (which.cloned(), c, px.to_bits());
        if !self.glyphs.contains_key(&key) {
            let glyph = font.rasterize(c, px);
            if self.glyphs.len() >= MAX_CACHED_GLYPHS || self.bytes + glyph.1.len() > MAX_CACHED_BYTES {
                self.glyphs.clear();
                self.bytes = 0;
            }
            self.bytes += glyph.1.len();
            self.glyphs.insert(key.clone(), glyph);
        }
        &self.glyphs[&key]
    }
}

fn raster(bytes: &[u8], resource: &ResourceRef) -> Result<Image> {
    let mut header = png::Decoder::new(std::io::Cursor::new(bytes));
    let (w, h) = header.read_header_info().with_context(|| format!("reading {resource}"))?.size();
    check_picture_size(w, h).with_context(|| format!("decoding {resource}"))?;
    Ok(Image::Raster(Pixmap::decode_png(bytes).map_err(|e| anyhow!("decoding {resource}: {e}"))?))
}

/// Draws `commands` into a transparent tile of `size`; anything outside it is clipped. Scrolling text
/// is placed for `now`, keeping its place in `scrolls`.
pub fn render(
    commands: &[Command],
    size: (u32, u32),
    font: &Font,
    images: &mut ResourceCache,
    read_resource: ReadResource,
    scrolls: &mut Scrolls,
    now: Instant,
) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new(size.0, size.1).context("a tile can't be empty")?;
    for command in commands {
        match command {
            Command::Text { text, x, y, size, color, align, fit, font: chosen } => {
                let (font, glyphs) = images.text_font(chosen.as_ref(), font, read_resource)?;
                let measure = |line: &str, px: f32| line.chars().map(|c| font.metrics(c, px).advance_width).sum::<f32>();
                let laid = text::lay_out(text, *size, *align, *fit, &measure);
                let pan = laid.pan.map_or(0.0, |pan| pan.offset(scrolls.elapsed(&format!("{x},{y}:{text}"), now)));
                let clip = laid.clip.map(|w| (*x, *x + w));
                let mut face = Face { font, which: chosen.as_ref(), glyphs };
                for line in &laid.lines {
                    draw_line(&mut pixmap, &mut face, &line.text, (x + line.x - pan, y + line.y), laid.px, *color, clip);
                }
            }
            Command::Rect { area, fill, stroke, radius, shadow } => {
                if let Some(shadow) = shadow
                    && area.w > 0.0
                    && area.h > 0.0
                {
                    draw_shadow(&mut pixmap, shadow, *area, radius.clamp(0.0, area.w.min(area.h) / 2.0));
                }
                if let Some(path) = rounded_rect(*area, *radius) {
                    if let Some(fill) = fill {
                        pixmap.fill_path(&path, &fill.skia(*area), FillRule::Winding, Transform::identity(), None);
                    }
                    if let Some((color, width)) = stroke {
                        let stroke = Stroke { width: *width, ..Stroke::default() };
                        pixmap.stroke_path(&path, &color.paint(), &stroke, Transform::identity(), None);
                    }
                }
            }
            Command::Bar { fraction, area, color } => {
                let radius = area.h / 2.0;
                if let Some(track) = rounded_rect(*area, radius) {
                    pixmap.fill_path(&track, &color.with_alpha_scaled(64).paint(), FillRule::Winding, Transform::identity(), None);
                }
                let filled = Area { w: area.w * fraction.clamp(0.0, 1.0), ..*area };
                if let Some(bar) = rounded_rect(filled, radius.min(filled.w / 2.0)) {
                    pixmap.fill_path(&bar, &color.paint(), FillRule::Winding, Transform::identity(), None);
                }
            }
            Command::Graph { values, area, color, fill, min, max } => {
                if let Some(fill) = fill
                    && let Some(under) = graph_area_path(values, *area, *min, *max)
                {
                    pixmap.fill_path(&under, &fill.paint(), FillRule::Winding, Transform::identity(), None);
                }
                if let Some(path) = graph_path(values, *area, *min, *max) {
                    let stroke = Stroke { width: 2.0, line_join: LineJoin::Round, ..Stroke::default() };
                    pixmap.stroke_path(&path, &color.paint(), &stroke, Transform::identity(), None);
                }
            }
            Command::Image { resource, area, radius, filter, tint } => {
                let corners = rounded_corners(&pixmap, *area, *radius);
                let mut layer = tinted_layer(&pixmap, *tint)?;
                let target = layer.as_mut().unwrap_or(&mut pixmap);
                match images.get(resource, read_resource)? {
                    Some(Image::Raster(image)) => {
                        let scale = Transform::from_row(area.w / image.width() as f32, 0.0, 0.0, area.h / image.height() as f32, area.x, area.y);
                        let paint = PixmapPaint { quality: cpu_quality(*filter), ..PixmapPaint::default() };
                        target.draw_pixmap(0, 0, image.as_ref(), &paint, scale, corners.as_ref());
                    }
                    Some(Image::Astc { .. }) => bail!("{resource} is ASTC, which only the GPU draws"),
                    Some(Image::Vector(svg)) => {
                        let (width, height) = svg.size();
                        let scale = Transform::from_row(area.w / width, 0.0, 0.0, area.h / height, area.x, area.y);
                        match &corners {
                            None => svg.draw(scale, target).with_context(|| format!("drawing {resource}"))?,
                            Some(corners) => {
                                let mut shape = Pixmap::new(target.width(), target.height()).context("allocating an image layer")?;
                                svg.draw(scale, &mut shape).with_context(|| format!("drawing {resource}"))?;
                                target.draw_pixmap(0, 0, shape.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(corners));
                            }
                        }
                    }
                    None => {}
                }
                draw_tinted(&mut pixmap, layer, *tint);
            }
            Command::Sprite { sheet, index, area, radius, filter, tint } => {
                if let Some(cell) = sheet_cell(images, sheet, *index, read_resource)? {
                    let corners = rounded_corners(&pixmap, *area, *radius);
                    let mut layer = tinted_layer(&pixmap, *tint)?;
                    let target = layer.as_mut().unwrap_or(&mut pixmap);
                    let scale = Transform::from_row(area.w / cell.width() as f32, 0.0, 0.0, area.h / cell.height() as f32, area.x, area.y);
                    let paint = PixmapPaint { quality: cpu_quality(*filter), ..PixmapPaint::default() };
                    target.draw_pixmap(0, 0, cell.as_ref(), &paint, scale, corners.as_ref());
                    draw_tinted(&mut pixmap, layer, *tint);
                }
            }
            Command::Arc { cx, cy, r, from, to, width, color } => {
                if let Some(path) = arc_path(*cx, *cy, *r, *from, *to) {
                    let stroke = Stroke { width: *width, line_cap: LineCap::Round, ..Stroke::default() };
                    pixmap.stroke_path(&path, &color.paint(), &stroke, Transform::identity(), None);
                }
            }
            Command::Group { area, effect, commands } => {
                let mut layer = render(commands, size, font, images, read_resource, scrolls, now)?;
                if effect.clip {
                    keep_only(&mut layer, *area);
                }
                let paint = PixmapPaint { opacity: effect.alpha.clamp(0.0, 1.0), quality: tiny_skia::FilterQuality::Bilinear, ..PixmapPaint::default() };
                pixmap.draw_pixmap(0, 0, layer.as_ref(), &paint, effect.skia_transform(*area), None);
            }
            Command::Path { path, area, fill, stroke } => {
                if let Some(placed) = skia_path(&path.placed(*area)?) {
                    if let Some(fill) = fill {
                        pixmap.fill_path(&placed, &fill.skia(*area), FillRule::Winding, Transform::identity(), None);
                    }
                    if let Some((color, width)) = stroke {
                        let stroke = Stroke { width: *width, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Stroke::default() };
                        pixmap.stroke_path(&placed, &color.paint(), &stroke, Transform::identity(), None);
                    }
                }
            }
        }
    }
    Ok(pixmap)
}

/// A layer to draw a tinted image on first, or none when there's no tint.
fn tinted_layer(pixmap: &Pixmap, tint: Option<Color>) -> Result<Option<Pixmap>> {
    tint.map(|_| Pixmap::new(pixmap.width(), pixmap.height()).context("allocating a tint layer")).transpose()
}

/// Multiplies `layer`'s premultiplied pixels by `tint`'s, as the GPU's `shadeBitmap` does, then draws it.
fn draw_tinted(pixmap: &mut Pixmap, layer: Option<Pixmap>, tint: Option<Color>) {
    let (Some(mut layer), Some(tint)) = (layer, tint) else { return };
    let a = u32::from(tint.a);
    let by = [u32::from(tint.r) * a / 255, u32::from(tint.g) * a / 255, u32::from(tint.b) * a / 255, a];
    for pixel in layer.data_mut().as_chunks_mut::<4>().0 {
        for (channel, by) in pixel.iter_mut().zip(by) {
            *channel = ((u32::from(*channel) * by + 127) / 255) as u8;
        }
    }
    pixmap.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// Clears everything outside `area`, for a group that clips to its box.
fn keep_only(layer: &mut Pixmap, area: Area) {
    let (w, h) = (layer.width() as f32, layer.height() as f32);
    let (left, top, right, bottom) = (area.x.max(0.0), area.y.max(0.0), (area.x + area.w).min(w), (area.y + area.h).min(h));
    let clear = SkiaPaint { blend_mode: tiny_skia::BlendMode::Clear, ..SkiaPaint::default() };
    for (x, y, rw, rh) in [(0.0, 0.0, w, top), (0.0, bottom, w, h - bottom), (0.0, top, left, bottom - top), (right, top, w - right, bottom - top)] {
        if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, rw, rh) {
            layer.fill_rect(rect, &clear, Transform::identity(), None);
        }
    }
}

/// A shadow pixel by pixel, with the same falloff a GPU uses.
fn draw_shadow(pixmap: &mut Pixmap, shadow: &Shadow, area: Area, radius: f32) {
    let shape = shadow.moved(area);
    let reach = shadow.blur / 2.0 + 1.0;
    let (left, top) = ((shape.x - reach).floor().max(0.0) as i32, (shape.y - reach).floor().max(0.0) as i32);
    let (right, bottom) = ((shape.x + shape.w + reach).ceil() as i32, (shape.y + shape.h + reach).ceil() as i32);
    for y in top..bottom.min(pixmap.height() as i32) {
        for x in left..right.min(pixmap.width() as i32) {
            let distance = round_box_distance((x as f32 + 0.5, y as f32 + 0.5), shape, radius);
            let coverage = Shadow::coverage(distance, shadow.blur);
            blend(pixmap, x, y, shadow.color, (coverage * 255.0).round() as u8);
        }
    }
}

fn skia_path(path: &BezPath) -> Option<Path> {
    let point = |p: kurbo::Point| (p.x as f32, p.y as f32);
    let mut builder = PathBuilder::new();
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(p) => {
                let (x, y) = point(p);
                builder.move_to(x, y);
            }
            PathEl::LineTo(p) => {
                let (x, y) = point(p);
                builder.line_to(x, y);
            }
            PathEl::QuadTo(c, p) => {
                let ((cx, cy), (x, y)) = (point(c), point(p));
                builder.quad_to(cx, cy, x, y);
            }
            PathEl::CurveTo(a, b, p) => {
                let ((ax, ay), (bx, by), (x, y)) = (point(a), point(b), point(p));
                builder.cubic_to(ax, ay, bx, by, x, y);
            }
            PathEl::ClosePath => builder.close(),
        }
    }
    builder.finish()
}

/// `commands` drawn both ways, for checking a GPU against the rasteriser: the rasteriser's tile as
/// premultiplied ARGB, and the scene a GPU draws. They use only the built-in font and no resources.
pub fn rasterised_and_scene(commands: &[Command], size: (u32, u32), font: &Font) -> Result<(Vec<u32>, Vec<Shape>)> {
    let no_assets = |resource: &ResourceRef| -> Result<Option<Vec<u8>>> { bail!("these commands have no {resource}") };
    let now = Instant::now();
    let tile = render(commands, size, font, &mut ResourceCache::new(), &no_assets, &mut Scrolls::default(), now)?;
    let shapes = scene(commands, font, &mut ResourceCache::new(), &mut SceneCache::default(), &no_assets, &mut Scrolls::default(), now)?;
    Ok((to_argb(&tile), shapes))
}

/// The tile as premultiplied ARGB words, the key layer's format.
pub fn to_argb(pixmap: &Pixmap) -> Vec<u32> {
    let (pixels, _) = pixmap.data().as_chunks::<4>();
    pixels
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}

/// A font to draw text with, and where its glyphs are cached.
struct Face<'a> {
    font: &'a Font,
    /// The module's own font, or `None` for the built-in one
    which: Option<&'a Resource>,
    glyphs: &'a mut GlyphCache,
}

/// One line with its top-left at `at`; with `clip`, only between those two x positions.
fn draw_line(pixmap: &mut Pixmap, face: &mut Face, line: &str, at: (f32, f32), px: f32, color: Color, clip: Option<(f32, f32)>) {
    let ascent = face.font.horizontal_line_metrics(px).map_or(px * 0.8, |m| m.ascent);
    let baseline = at.1 + ascent;
    let (left, right) = clip.map_or((i32::MIN, i32::MAX), |(l, r)| (l.floor() as i32, r.ceil() as i32));
    let shadow = Color { r: 0, g: 0, b: 0, a: SHADOW_ALPHA }.with_alpha_scaled(color.a);
    for (offset, color) in [(SHADOW_OFFSET, shadow), (0.0, color)] {
        let mut pen = at.0 + offset;
        for c in line.chars() {
            let (metrics, coverage) = face.glyphs.glyph(face.font, face.which, c, px);
            let gx = pen.round() as i32 + metrics.xmin;
            let gy = (baseline + offset).round() as i32 - metrics.ymin - metrics.height as i32;
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let px_x = gx + col as i32;
                    if px_x >= left && px_x < right {
                        blend(pixmap, px_x, gy + row as i32, color, coverage[row * metrics.width + col]);
                    }
                }
            }
            pen += metrics.advance_width;
        }
    }
}

/// Source-over of `color` at `coverage` onto one premultiplied RGBA pixel.
fn blend(pixmap: &mut Pixmap, x: i32, y: i32, color: Color, coverage: u8) {
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    if coverage == 0 || x < 0 || y < 0 || x >= width || y >= height {
        return;
    }
    let a = color.a as u32 * coverage as u32 / 255;
    let keep = 255 - a;
    let at = (y * width + x) as usize * 4;
    let pixel = &mut pixmap.data_mut()[at..at + 4];
    for (channel, source) in pixel.iter_mut().zip([color.r, color.g, color.b]) {
        *channel = ((source as u32 * a + *channel as u32 * keep + 127) / 255) as u8;
    }
    pixel[3] = (a + (pixel[3] as u32 * keep + 127) / 255) as u8;
}

/// A mask that keeps `area` with rounded corners; `None` when nothing is rounded.
fn rounded_corners(pixmap: &Pixmap, area: Area, radius: f32) -> Option<Mask> {
    if radius <= 0.0 {
        return None;
    }
    let mut mask = Mask::new(pixmap.width(), pixmap.height())?;
    mask.fill_path(&rounded_rect(area, radius)?, FillRule::Winding, true, Transform::identity());
    Some(mask)
}

fn rounded_rect(area: Area, radius: f32) -> Option<Path> {
    let Area { x, y, w, h } = area;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.clamp(0.0, w.min(h) / 2.0);
    let k = r * KAPPA;
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(x + w - r, y);
    path.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    path.line_to(x + w, y + h - r);
    path.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    path.line_to(x + r, y + h);
    path.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    path.line_to(x, y + r);
    path.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    path.close();
    path.finish()
}

fn graph_points(values: &[f32], area: Area, min: Option<f32>, max: Option<f32>) -> Option<Vec<(f32, f32)>> {
    if values.len() < 2 {
        return None;
    }
    let low = min.unwrap_or_else(|| values.iter().copied().fold(f32::INFINITY, f32::min));
    let high = max.unwrap_or_else(|| values.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    let span = if high > low { high - low } else { 1.0 };
    let step = area.w / (values.len() - 1) as f32;
    let point = |(i, value): (usize, &f32)| (area.x + i as f32 * step, area.y + area.h - ((value - low) / span).clamp(0.0, 1.0) * area.h);
    Some(values.iter().enumerate().map(point).collect())
}

fn graph_path(values: &[f32], area: Area, min: Option<f32>, max: Option<f32>) -> Option<Path> {
    let points = graph_points(values, area, min, max)?;
    let mut path = PathBuilder::new();
    path.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        path.line_to(x, y);
    }
    path.finish()
}

/// The line closed down to the area's bottom edge.
fn graph_area_path(values: &[f32], area: Area, min: Option<f32>, max: Option<f32>) -> Option<Path> {
    let points = graph_points(values, area, min, max)?;
    let bottom = area.y + area.h;
    let mut path = PathBuilder::new();
    path.move_to(points[0].0, bottom);
    for &(x, y) in &points {
        path.line_to(x, y);
    }
    path.line_to(points[points.len() - 1].0, bottom);
    path.close();
    path.finish()
}

fn arc_path(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Option<Path> {
    let sweep = without_extra_turns(f64::from(to) - f64::from(from)) as f32;
    let steps = (sweep.abs() / ARC_STEP_DEGREES).ceil().max(1.0) as usize;
    let point = |degrees: f32| {
        let radians = degrees * PI / 180.0;
        (cx + r * radians.sin(), cy - r * radians.cos())
    };
    let mut path = PathBuilder::new();
    let (x, y) = point(from);
    path.move_to(x, y);
    for i in 1..=steps {
        let (x, y) = point(from + sweep * i as f32 / steps as f32);
        path.line_to(x, y);
    }
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colors() {
        assert_eq!(Color::parse("#ff8000").unwrap(), Color { r: 255, g: 128, b: 0, a: 255 });
        assert_eq!(Color::parse("#00000080").unwrap(), Color { r: 0, g: 0, b: 0, a: 128 });
        for bad in ["ff8000", "#ff80", "#gg0000"] {
            assert!(Color::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_boards_picture_gives_its_size_and_anything_else_says_why_not() {
        let blocks = vec![0; 3 * 2 * 16];
        let file = glassdeck_astc::AstcImage::new(glassdeck_astc::Block::FOUR, 12, 6, blocks).unwrap().to_file();
        assert_eq!(picture_size(&zstd::bulk::compress(&file, 3).unwrap()).unwrap(), (12, 6));
        let not_astc = zstd::bulk::compress(&[7; 32], 3).unwrap();
        assert!(format!("{:#}", picture_size(&not_astc).unwrap_err()).contains("not an .astc file"));
        assert!(format!("{:#}", picture_size(&ZSTD_MAGIC).unwrap_err()).contains("unpacking its header"));
        assert!(format!("{:#}", picture_size(b"GIF89a").unwrap_err()).contains("isn't a PNG"));
    }

    fn packed_astc(width: u32, height: u32, blocks_len: usize) -> Vec<u8> {
        let mut file = glassdeck_astc::AstcImage::new(glassdeck_astc::Block::FOUR, 4, 4, vec![0; ASTC_BLOCK_BYTES]).unwrap().to_file();
        file.truncate(glassdeck_astc::HEADER_BYTES);
        file[7..10].copy_from_slice(&width.to_le_bytes()[..3]);
        file[10..13].copy_from_slice(&height.to_le_bytes()[..3]);
        file.resize(glassdeck_astc::HEADER_BYTES + blocks_len, 0);
        zstd::bulk::compress(&file, 3).unwrap()
    }

    fn astc_problem(bytes: &[u8]) -> String {
        let cover = ResourceRef::Live(glassdeck_luau::LiveName::parse("cover").unwrap());
        match astc(bytes, &cover) {
            Ok(_) => "it was read".into(),
            Err(e) => format!("{e:#}"),
        }
    }

    #[test]
    fn a_boards_picture_is_checked_before_its_blocks_are_unpacked() {
        assert_eq!(astc_problem(&packed_astc(12, 6, 3 * 2 * ASTC_BLOCK_BYTES)), "it was read");

        let mut huge_then_damaged = packed_astc(60_000, 60_000, 0);
        huge_then_damaged.extend_from_slice(&[0xff; 8]);
        assert!(astc_problem(&huge_then_damaged).contains("60000x60000 is too big to draw"), "{}", astc_problem(&huge_then_damaged));

        assert!(astc_problem(&packed_astc(12, 6, 3 * 2 * ASTC_BLOCK_BYTES + 1)).contains("has more after its 12x6 picture"));
        assert!(astc_problem(&packed_astc(12, 6, 3 * 2 * ASTC_BLOCK_BYTES - 1)).contains("bytes, not 95"));
        assert!(astc_problem(&packed_astc(12, 6, 0)).contains("bytes, not 0"));
    }

    #[test]
    fn rect_fills_only_its_area() {
        let commands = [Command::Rect {
            area: Area { x: 2.0, y: 2.0, w: 4.0, h: 4.0 },
            fill: Some(Color { r: 255, g: 0, b: 0, a: 255 }.into()),
            stroke: None,
            radius: 0.0,
            shadow: None,
        }];
        let no_assets = |resource: &ResourceRef| -> Result<Option<Vec<u8>>> { bail!("no {resource}") };
        let tile = render(&commands, (8, 8), test_font(), &mut ResourceCache::new(), &no_assets, &mut Scrolls::default(), Instant::now()).unwrap();
        let argb = to_argb(&tile);
        assert_eq!(argb[3 * 8 + 3], 0xFF_FF_00_00);
        assert_eq!(argb[0], 0);
    }

    #[test]
    fn graph_fill_paints_only_under_the_line() {
        let red = Color { r: 255, g: 0, b: 0, a: 255 };
        let commands = [Command::Graph {
            values: vec![2.0, 2.0],
            area: Area { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
            color: red,
            fill: Some(Color { r: 0, g: 0, b: 255, a: 255 }),
            min: Some(0.0),
            max: Some(8.0),
        }];
        let no_assets = |resource: &ResourceRef| -> Result<Option<Vec<u8>>> { bail!("no {resource}") };
        let tile = render(&commands, (8, 8), test_font(), &mut ResourceCache::new(), &no_assets, &mut Scrolls::default(), Instant::now()).unwrap();
        let argb = to_argb(&tile);
        assert_eq!(argb[7 * 8 + 4], 0xFF_00_00_FF, "below the line");
        assert_eq!(argb[8 + 4], 0, "above the line");
    }

    #[test]
    fn a_missing_resource_fails_loudly() {
        let name = glassdeck_package::ResourceName::parse("missing.png").unwrap();
        let missing = ResourceRef::Packaged(glassdeck_package::Resource { kind: glassdeck_package::ResourceKind::Keyboard, name });
        let commands = [Command::Image { resource: missing, area: Area { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, radius: 0.0, filter: Filter::Linear, tint: None }];
        let no_assets = |resource: &ResourceRef| -> Result<Option<Vec<u8>>> { bail!("no {resource}") };
        assert!(render(&commands, (8, 8), test_font(), &mut ResourceCache::new(), &no_assets, &mut Scrolls::default(), Instant::now()).is_err());
    }

    #[test]
    fn a_live_resource_not_sent_yet_draws_nothing() {
        let cover = ResourceRef::Live(glassdeck_luau::LiveName::parse("cover").unwrap());
        let commands = [Command::Image { resource: cover, area: Area { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, radius: 0.0, filter: Filter::Linear, tint: None }];
        let not_yet = |_: &ResourceRef| -> Result<Option<Vec<u8>>> { Ok(None) };
        let tile = render(&commands, (8, 8), test_font(), &mut ResourceCache::new(), &not_yet, &mut Scrolls::default(), Instant::now()).unwrap();
        assert!(tile.pixels().iter().all(|p| p.alpha() == 0));
    }

    #[test]
    fn a_tint_multiplies_an_images_colours() {
        let name = glassdeck_package::ResourceName::parse("white.png").unwrap();
        let white = ResourceRef::Packaged(glassdeck_package::Resource { kind: glassdeck_package::ResourceKind::Keyboard, name });
        let mut png = Pixmap::new(2, 2).unwrap();
        png.fill(tiny_skia::Color::WHITE);
        let png = png.encode_png().unwrap();
        let read = |_: &ResourceRef| -> Result<Option<Vec<u8>>> { Ok(Some(png.clone())) };
        let draw = |tint| {
            let commands = [Command::Image { resource: white.clone(), area: Area { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, radius: 0.0, filter: Filter::Nearest, tint }];
            render(&commands, (4, 4), test_font(), &mut ResourceCache::new(), &read, &mut Scrolls::default(), Instant::now()).unwrap().data()[..4].to_vec()
        };
        assert_eq!(draw(None), [255, 255, 255, 255]);
        assert_eq!(draw(Some(Color { r: 255, g: 0, b: 128, a: 255 })), [255, 0, 128, 255]);
        assert_eq!(draw(Some(Color { r: 255, g: 255, b: 255, a: 128 })), [128, 128, 128, 128], "a translucent tint fades it");
    }

    #[test]
    fn opaque_blend_takes_the_color() {
        let mut pixmap = Pixmap::new(1, 1).unwrap();
        blend(&mut pixmap, 0, 0, Color { r: 10, g: 20, b: 30, a: 255 }, 255);
        assert_eq!(pixmap.data(), &[10, 20, 30, 255]);
        blend(&mut pixmap, 5, 5, Color::WHITE, 255);
    }

    fn test_font() -> &'static Font {
        crate::built_in_font()
    }

    #[test]
    fn the_built_in_font_draws_latin_cyrillic_and_japanese() {
        let font = test_font();
        for c in ['A', 'ж', 'あ', '漢'] {
            let (metrics, coverage) = font.rasterize(c, 24.0);
            assert!(metrics.width > 0 && coverage.iter().any(|&a| a > 128), "{c} drew nothing");
        }
    }
}
