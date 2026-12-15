use fontdue::Font;

use crate::widgets::Change;
use glassdeck_layout::{KEY_RADIUS, Layout, PANEL_HEIGHT, PANEL_WIDTH, Variant};

use std::sync::Arc;

use resvg::tiny_skia::{FilterQuality, Paint, Pattern, Pixmap, SpreadMode, Transform};

use crate::key_icons::{self, Icon};
use glassdeck_layout::keymap::Keymap;

/// Keycaps as the app's Overview draws them, in panel pixels: a translucent cap with a faint
/// border and a small label in its middle.
const CAP_FILL: u32 = 0x06_04_14;
const CAP_FILL_ALPHA: u8 = 77;
const CAP_BORDER: u32 = 0xFF_FF_FF;
const CAP_BORDER_ALPHA: u8 = 36;
const CAP_BORDER_WIDTH: f32 = 2.0;
const LABEL_PX: f32 = 17.0;
/// The least room left at each side of a label, which shrinks to keep it
const LABEL_SIDE_PAD: f32 = 11.0;
const LABEL_COLOR: u32 = 0xFF_FF_FF;
const LABEL_ALPHA: u8 = 217;
/// A placed key's slot name, in its top left corner
const NAME_PX: f32 = 11.0;
const NAME_PAD: f32 = 9.0;
const NAME_ALPHA: u8 = 140;
/// An icon's side, as a share of the key's shorter side
const ICON_SHARE: f32 = 0.42;

/// What the key labels need: a font and which keyboard layout to place them on.
#[derive(Clone)]
pub struct Labels {
    pub font: &'static Font,
    pub variant: Variant,
    /// What each key does, so remapping a key relabels it
    pub keymap: Keymap,
}

/// The ISO Enter key spans two of the layout's rectangles; only the upper one is labelled.
const ISO_ENTER_LOWER_HALF: usize = 59;

/// How Glassdeck draws one key.
#[derive(Clone, Debug, PartialEq)]
pub enum Cap {
    /// Keyboard's own: the key's label in its middle
    Label(String),
    /// A key a key layer placed: the slot's name small in the top left, and the key's face
    Placed { name: String, face: Face },
    /// Nothing at all, not even the cap
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    Empty,
    Text(String),
    Icon(Icon),
    /// Covers the whole cap, under the name
    Picture(Arc<Pixmap>),
}

/// Labels from the keymap's base layer, in the layout's key order, until profiles bring their own.
fn base_labels(keymap: &Keymap, variant: Variant) -> Vec<String> {
    (0..keymap.keys())
        .map(|key| match (variant, key) {
            (Variant::Iso, ISO_ENTER_LOWER_HALF) => String::new(),
            _ => keymap.label(0, key),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OverlayPixel {
    index: u32,
    color: u32,
    alpha: u8,
}

/// Pre-rendered key labels, stored sparsely so compositing touches only covered pixels.
pub struct Overlay {
    width: usize,
    height: usize,
    pixels: Vec<OverlayPixel>,
}

impl Overlay {
    /// Draws the labels at the keys' real positions, scaled from the panel to `width` x `height`.
    pub fn build(labels: &Labels, width: usize, height: usize) -> Self {
        let Labels { font, variant, keymap } = labels;
        let variant = *variant;
        let mut canvas = Canvas { width, height, pixels: Vec::new() };
        let (scale_x, scale_y) = (width as f32 / PANEL_WIDTH, height as f32 / PANEL_HEIGHT);
        let layout = Layout::new(variant);
        for (key, label) in layout.keys.iter().zip(base_labels(keymap, variant)) {
            canvas.keycap(font, cap_rect(key, scale_x, scale_y), &label, scale_x, scale_y);
        }
        Self { width, height, pixels: canvas.pixels }
    }

    /// Every key's cap with its label, each covering just that key, as the key layer's label layers start.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn all_key_labels(labels: &Labels, width: usize, height: usize) -> Vec<Change> {
        let all: Vec<(usize, Cap)> = base_labels(&labels.keymap, labels.variant).into_iter().map(Cap::Label).enumerate().collect();
        Self::caps(labels, &all, width, height)
    }

    /// Each changed key's cap redrawn, covering just that key. The ISO Enter's lower half is never drawn.
    pub fn caps(labels: &Labels, changes: &[(usize, Cap)], width: usize, height: usize) -> Vec<Change> {
        let (scale_x, scale_y) = (width as f32 / PANEL_WIDTH, height as f32 / PANEL_HEIGHT);
        let layout = Layout::new(labels.variant);
        changes
            .iter()
            .filter(|(key, _)| !(labels.variant == Variant::Iso && *key == ISO_ENTER_LOWER_HALF))
            .filter_map(|(key, look)| layout.keys.get(*key).map(|rect| (cap_rect(rect, scale_x, scale_y), look)))
            .map(|(cap, look)| {
                let (w, h) = (cap.w.max(0) as usize, cap.h.max(0) as usize);
                let mut canvas = Canvas { width: w, height: h, pixels: Vec::new() };
                let at_origin = Rect { x: 0, y: 0, ..cap };
                match look {
                    Cap::Label(label) => canvas.keycap(labels.font, at_origin, label, scale_x, scale_y),
                    Cap::Placed { name, face } => canvas.placed(labels.font, at_origin, name, face, scale_x, scale_y),
                    Cap::Nothing => {}
                }
                let mut pixels = vec![0u32; w * h];
                for p in &canvas.pixels {
                    let dst = &mut pixels[p.index as usize];
                    *dst = over_premultiplied(*dst, p.color, p.alpha);
                }
                let at = glassdeck_gpu::widgets::rect::Rect { x: cap.x as u32, y: cap.y as u32, w: w as u32, h: h as u32 };
                Change::Label { at, pixels }
            })
            .collect()
    }

    /// The size a key's cap is drawn at on a `width` by `height` key layer.
    pub fn cap_size(labels: &Labels, key: usize, width: usize, height: usize) -> Option<(u32, u32)> {
        let (scale_x, scale_y) = (width as f32 / PANEL_WIDTH, height as f32 / PANEL_HEIGHT);
        let cap = cap_rect(Layout::new(labels.variant).keys.get(key)?, scale_x, scale_y);
        Some((u32::try_from(cap.w).ok()?.max(1), u32::try_from(cap.h).ok()?.max(1)))
    }

    #[cfg(windows)]
    pub fn fits(&self, width: usize, height: usize) -> bool {
        (self.width, self.height) == (width, height)
    }

    #[cfg(windows)]
    pub fn composite_onto(&self, frame: &mut [u32]) {
        for p in &self.pixels {
            let dst = &mut frame[p.index as usize];
            *dst = blend(*dst, p.color, p.alpha);
        }
    }

    /// The labels as a premultiplied-alpha ARGB image, for a display plane that blends in hardware.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn premultiplied_argb(&self) -> Vec<u32> {
        let mut image = vec![0u32; self.width * self.height];
        for p in &self.pixels {
            let dst = &mut image[p.index as usize];
            *dst = over_premultiplied(*dst, p.color, p.alpha);
        }
        image
    }
}

fn cap_rect(key: &glassdeck_layout::Rect, scale_x: f32, scale_y: f32) -> Rect {
    Rect {
        x: (key.x * scale_x).round() as i32,
        y: (key.y * scale_y).round() as i32,
        w: (key.width * scale_x).round() as i32,
        h: (key.height * scale_y).round() as i32,
    }
}

/// The preferred size, or smaller if the label would overflow its key.
fn fitted_size(font: &Font, label: &str, preferred_px: f32, max_width: f32) -> f32 {
    let width = text_width(font, label, preferred_px);
    if width > max_width { preferred_px * max_width / width } else { preferred_px }
}

fn text_width(font: &Font, text: &str, px: f32) -> f32 {
    text.chars().map(|c| font.metrics(c, px).advance_width).sum()
}

/// Where `label` starts and its baseline, so it's centred across `cap` with its capitals centred
/// down it.
fn centred(font: &Font, label: &str, px: f32, cap: Rect) -> (f32, f32) {
    let capital_height = font.metrics('H', px).height as f32;
    let left = cap.x as f32 + (cap.w as f32 - text_width(font, label, px)) / 2.0;
    (left, cap.y as f32 + (cap.h as f32 + capital_height) / 2.0)
}

#[derive(Clone, Copy)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<OverlayPixel>,
}

impl Canvas {
    fn plot(&mut self, x: i32, y: i32, color: u32, alpha: u8) {
        let inside = x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height;
        if inside && alpha > 0 {
            let index = (y as usize * self.width + x as usize) as u32;
            self.pixels.push(OverlayPixel { index, color, alpha });
        }
    }

    fn keycap(&mut self, font: &Font, cap: Rect, label: &str, scale_x: f32, scale_y: f32) {
        self.cap(cap, KEY_RADIUS * scale_y, CAP_BORDER_WIDTH * scale_y);
        let label_px = fitted_size(font, label, LABEL_PX * scale_y, cap.w as f32 - 2.0 * LABEL_SIDE_PAD * scale_x);
        let (left, baseline) = centred(font, label, label_px, cap);
        self.text(font, label, left, baseline, label_px, LABEL_COLOR, LABEL_ALPHA);
    }

    /// A placed key: the cap, the slot's name small in its top left, and the key's face in its middle.
    fn placed(&mut self, font: &Font, cap: Rect, name: &str, face: &Face, scale_x: f32, scale_y: f32) {
        self.cap(cap, KEY_RADIUS * scale_y, CAP_BORDER_WIDTH * scale_y);
        if let Face::Picture(picture) = face {
            self.picture(cap, KEY_RADIUS * scale_y, picture);
        }
        let name_px = NAME_PX * scale_y;
        let capital_height = font.metrics('H', name_px).height as f32;
        let (left, top) = (cap.x as f32 + NAME_PAD * scale_x, cap.y as f32 + NAME_PAD * scale_y);
        self.text(font, name, left, top + capital_height, name_px, LABEL_COLOR, NAME_ALPHA);
        match face {
            Face::Empty | Face::Picture(_) => {}
            Face::Text(text) => {
                let px = fitted_size(font, text, LABEL_PX * scale_y, cap.w as f32 - 2.0 * LABEL_SIDE_PAD * scale_x);
                let (left, baseline) = centred(font, text, px, cap);
                self.text(font, text, left, baseline, px, LABEL_COLOR, LABEL_ALPHA);
            }
            Face::Icon(icon) => {
                let size = (cap.w.min(cap.h) as f32 * ICON_SHARE).round().max(1.0) as i32;
                let (x0, y0) = (cap.x + (cap.w - size) / 2, cap.y + (cap.h - size) / 2);
                for (i, coverage) in key_icons::coverage(*icon, size as u32).into_iter().enumerate() {
                    let alpha = (u32::from(coverage) * u32::from(LABEL_ALPHA) / 255) as u8;
                    self.plot(x0 + i as i32 % size, y0 + i as i32 / size, LABEL_COLOR, alpha);
                }
            }
        }
    }

    /// `picture` scaled to cover the rounded cap, its middle kept.
    fn picture(&mut self, r: Rect, radius: f32, picture: &Pixmap) {
        let Some(mut covered) = Pixmap::new(r.w.max(1) as u32, r.h.max(1) as u32) else { return };
        let scale = (r.w as f32 / picture.width() as f32).max(r.h as f32 / picture.height() as f32);
        let (dx, dy) = ((r.w as f32 - picture.width() as f32 * scale) / 2.0, (r.h as f32 - picture.height() as f32 * scale) / 2.0);
        let shader = Pattern::new(picture.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, Transform::from_row(scale, 0.0, 0.0, scale, dx, dy));
        let paint = Paint { shader, ..Paint::default() };
        let whole = resvg::tiny_skia::Rect::from_xywh(0.0, 0.0, r.w as f32, r.h as f32).expect("a cap has a size");
        covered.fill_rect(whole, &paint, Transform::identity(), None);
        let (half_w, half_h) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
        let radius = radius.min(half_w).min(half_h);
        let width = covered.width() as i32;
        for (i, pixel) in covered.pixels().iter().enumerate() {
            let (x, y) = (i as i32 % width, i as i32 / width);
            let edge = rounded_box_distance(x as f32 + 0.5 - half_w, y as f32 + 0.5 - half_h, half_w, half_h, radius);
            let inside = (0.5 - edge).clamp(0.0, 1.0);
            let color = pixel.demultiply();
            let rgb = u32::from(color.red()) << 16 | u32::from(color.green()) << 8 | u32::from(color.blue());
            self.plot(r.x + x, r.y + y, rgb, (f32::from(color.alpha()) * inside) as u8);
        }
    }

    /// A rounded keycap: the fill, then the border ring over it, both anti-aliased at the corners.
    fn cap(&mut self, r: Rect, radius: f32, border: f32) {
        let (half_w, half_h) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
        let radius = radius.min(half_w).min(half_h);
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let (px, py) = (x as f32 + 0.5 - r.x as f32 - half_w, y as f32 + 0.5 - r.y as f32 - half_h);
                let edge = rounded_box_distance(px, py, half_w, half_h, radius);
                let inside = (0.5 - edge).clamp(0.0, 1.0);
                let ring = inside - (0.5 - (edge + border)).clamp(0.0, 1.0);
                self.plot(x, y, CAP_FILL, (inside * CAP_FILL_ALPHA as f32) as u8);
                self.plot(x, y, CAP_BORDER, (ring * CAP_BORDER_ALPHA as f32) as u8);
            }
        }
    }

    /// `text` starting at `left`, on `baseline`.
    fn text(&mut self, font: &Font, text: &str, left: f32, baseline: f32, px: f32, color: u32, alpha: u8) {
        let mut pen_x = left;
        for c in text.chars() {
            let (metrics, coverage) = font.rasterize(c, px);
            let gx = pen_x.round() as i32 + metrics.xmin;
            let gy = baseline.round() as i32 - metrics.ymin - metrics.height as i32;
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let a = (coverage[row * metrics.width + col] as u32 * alpha as u32 / 255) as u8;
                    self.plot(gx + col as i32, gy + row as i32, color, a);
                }
            }
            pen_x += metrics.advance_width;
        }
    }
}

/// Signed distance from a point (relative to the box's centre) to a rounded box's edge; negative inside.
fn rounded_box_distance(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let (qx, qy) = (px.abs() - (half_w - radius), py.abs() - (half_h - radius));
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

#[cfg_attr(not(windows), allow(dead_code))]
fn blend(dst: u32, src: u32, alpha: u8) -> u32 {
    let a = alpha as u32;
    let mix = |shift: u32| {
        let s = (src >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        ((s * a + d * (255 - a) + 127) / 255) << shift
    };
    mix(16) | mix(8) | mix(0)
}

/// Porter-Duff "source over" for a straight-alpha source onto a premultiplied ARGB destination.
#[cfg_attr(windows, allow(dead_code))]
fn over_premultiplied(dst: u32, color: u32, alpha: u8) -> u32 {
    let a = alpha as u32;
    let keep = 255 - a;
    let scale = |v: u32| (v * keep + 127) / 255;
    let channel = |shift: u32| ((((color >> shift) & 0xFF) * a + 127) / 255 + scale((dst >> shift) & 0xFF)) << shift;
    (a + scale(dst >> 24)) << 24 | channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_blend_takes_source() {
        assert_eq!(blend(0x12_34_56, 0xAB_CD_EF, 255), 0xAB_CD_EF);
    }

    #[test]
    fn transparent_blend_keeps_destination() {
        assert_eq!(blend(0x12_34_56, 0xAB_CD_EF, 0), 0x12_34_56);
    }

    #[test]
    fn half_blend_mixes_each_channel() {
        assert_eq!(blend(0x00_00_00, 0xFE_FE_FE, 128), 0x7F_7F_7F);
    }

    #[test]
    fn opaque_label_pixel_is_stored_as_is() {
        assert_eq!(over_premultiplied(0, 0xAB_CD_EF, 255), 0xFF_AB_CD_EF);
    }

    #[test]
    fn translucent_label_pixel_is_premultiplied() {
        assert_eq!(over_premultiplied(0, 0xFF_FF_FF, 128), 0x80_80_80_80);
    }

    #[test]
    fn label_over_shadow_stays_opaque_where_the_shadow_was() {
        let shadow = over_premultiplied(0, 0x00_00_00, 255);
        assert_eq!(over_premultiplied(shadow, 0xFF_FF_FF, 128), 0xFF_80_80_80);
    }

    #[test]
    fn the_iso_enters_lower_half_is_never_drawn_and_nothing_draws_nothing() {
        let labels = Labels { font: crate::built_in_font(), variant: Variant::Iso, keymap: Keymap::default_for(Variant::Iso) };
        let caps = [(2, Cap::Label("A".into())), (3, Cap::Nothing), (ISO_ENTER_LOWER_HALF, Cap::Label("A".into()))];
        let changes = Overlay::caps(&labels, &caps, PANEL_WIDTH as usize, PANEL_HEIGHT as usize);
        assert_eq!(changes.len(), 2, "the lower half is left out");
        let Change::Label { pixels, .. } = &changes[1] else { panic!("a cap") };
        assert!(pixels.iter().all(|&p| p == 0), "nothing is drawn");
    }

    #[test]
    fn a_placed_key_shows_its_name_top_left_and_its_icon_in_the_middle() {
        let font = crate::built_in_font();
        let cap = Rect { x: 0, y: 0, w: 120, h: 120 };
        let ink = |face: &Face| {
            let mut canvas = Canvas { width: 120, height: 120, pixels: Vec::new() };
            canvas.placed(font, cap, "F8", face, 1.0, 1.0);
            canvas.pixels.into_iter().filter(|p| p.color == LABEL_COLOR && p.alpha > CAP_BORDER_ALPHA).map(|p| ((p.index % 120) as i32, (p.index / 120) as i32)).collect::<Vec<_>>()
        };
        let name_only = ink(&Face::Empty);
        assert!(name_only.iter().all(|&(x, y)| x < 40 && y < 30), "the name sits top left");
        let with_icon = ink(&Face::Icon(Icon::Play));
        let middle = with_icon.iter().filter(|&&(x, y)| (40..80).contains(&x) && (40..80).contains(&y)).count();
        assert!(middle > 200, "the icon is in the middle: {middle}");
    }

    #[test]
    fn a_picture_covers_the_cap_inside_its_rounded_corners() {
        let mut green = Pixmap::new(8, 4).unwrap();
        green.fill(resvg::tiny_skia::Color::from_rgba8(0, 255, 0, 255));
        let mut canvas = Canvas { width: 100, height: 100, pixels: Vec::new() };
        canvas.picture(Rect { x: 0, y: 0, w: 100, h: 100 }, 20.0, &green);
        let alpha_at = |x: u32, y: u32| canvas.pixels.iter().find(|p| p.index == y * 100 + x).map_or(0, |p| p.alpha);
        assert_eq!(alpha_at(50, 50), 255);
        assert_eq!(alpha_at(0, 0), 0, "the corner is rounded off");
        assert!(canvas.pixels.iter().all(|p| p.color == 0x00_FF_00));
    }

    #[test]
    fn every_key_has_a_label() {
        for variant in [Variant::Ansi, Variant::Iso] {
            assert_eq!(base_labels(&Keymap::default_for(variant), variant).len(), Layout::new(variant).keys.len(), "{variant:?}");
        }
    }

    #[test]
    fn labels_sit_in_the_middle_of_their_key() {
        let font = crate::built_in_font();
        let cap = Rect { x: 40, y: 20, w: 200, h: 106 };
        for label in ["H", "Esc", "Backspace"] {
            let mut canvas = Canvas { width: 300, height: 150, pixels: Vec::new() };
            canvas.keycap(font, cap, label, 1.0, 1.0);
            let ink: Vec<(i32, i32)> = canvas
                .pixels
                .iter()
                .filter(|p| p.color == LABEL_COLOR && p.alpha > CAP_BORDER_ALPHA)
                .map(|p| ((p.index % 300) as i32, (p.index / 300) as i32))
                .collect();
            let (left, right) = (ink.iter().map(|p| p.0).min().unwrap(), ink.iter().map(|p| p.0).max().unwrap());
            let middle_x = (left + right) as f32 / 2.0;
            assert!((middle_x - (cap.x as f32 + cap.w as f32 / 2.0)).abs() <= 2.0, "{label} spans {left}..{right}");
        }
        let mut canvas = Canvas { width: 300, height: 150, pixels: Vec::new() };
        canvas.keycap(font, cap, "H", 1.0, 1.0);
        let rows: Vec<i32> = canvas
            .pixels
            .iter()
            .filter(|p| p.color == LABEL_COLOR && p.alpha > CAP_BORDER_ALPHA)
            .map(|p| (p.index / 300) as i32)
            .collect();
        let middle_y = (rows.iter().min().unwrap() + rows.iter().max().unwrap()) as f32 / 2.0;
        assert!((middle_y - (cap.y as f32 + cap.h as f32 / 2.0)).abs() <= 1.0, "H's rows centre on {middle_y}");
    }

    #[test]
    fn plots_outside_the_canvas_are_dropped() {
        let mut canvas = Canvas { width: 4, height: 4, pixels: Vec::new() };
        canvas.plot(-1, 0, 0, 255);
        canvas.plot(4, 0, 0, 255);
        canvas.plot(3, 3, 0, 255);
        assert_eq!(canvas.pixels, vec![OverlayPixel { index: 15, color: 0, alpha: 255 }]);
    }
}
