//! The shapes the rasteriser draws, as tiny-skia paths.

use std::f32::consts::PI;

use kurbo::{BezPath, PathEl};
use resvg::tiny_skia::{FillRule, Mask, Path, PathBuilder, Pixmap, Transform};

use super::Area;
use crate::path::without_extra_turns;

/// Bezier handle length for a quarter circle.
const KAPPA: f32 = 0.552_284_8;
const ARC_STEP_DEGREES: f32 = 3.0;

pub(super) fn skia_path(path: &BezPath) -> Option<Path> {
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

/// A mask that keeps `area` with rounded corners; `None` when nothing is rounded.
pub(super) fn rounded_corners(pixmap: &Pixmap, area: Area, radius: f32) -> Option<Mask> {
    if radius <= 0.0 {
        return None;
    }
    let mut mask = Mask::new(pixmap.width(), pixmap.height())?;
    mask.fill_path(&rounded_rect(area, radius)?, FillRule::Winding, true, Transform::identity());
    Some(mask)
}

pub(super) fn rounded_rect(area: Area, radius: f32) -> Option<Path> {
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

pub(super) fn graph_points(values: &[f32], area: Area, min: Option<f32>, max: Option<f32>) -> Option<Vec<(f32, f32)>> {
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

pub(super) fn graph_path(values: &[f32], area: Area, min: Option<f32>, max: Option<f32>) -> Option<Path> {
    let points = graph_points(values, area, min, max)?;
    let mut path = PathBuilder::new();
    path.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        path.line_to(x, y);
    }
    path.finish()
}

/// The line closed down to the area's bottom edge.
pub(super) fn graph_area_path(values: &[f32], area: Area, min: Option<f32>, max: Option<f32>) -> Option<Path> {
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

pub(super) fn arc_path(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Option<Path> {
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
