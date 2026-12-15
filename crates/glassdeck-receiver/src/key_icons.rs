//! The built-in key sets' icons, drawn white on a 24-unit square and scaled to the key.

use resvg::tiny_skia::{BlendMode, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

const UNITS: f32 = 24.0;
const STROKE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Previous,
    Play,
    Next,
    Mute,
    VolumeDown,
    VolumeUp,
    Lock,
    Dim,
    Bright,
    Sleep,
}

enum Op {
    Fill(Path),
    Stroke(Path),
    Erase(Path),
}

/// The icon's coverage on a `size` x `size` square, row by row.
pub fn coverage(icon: Icon, size: u32) -> Vec<u8> {
    let Some(mut pixmap) = Pixmap::new(size, size) else { return Vec::new() };
    let transform = Transform::from_scale(size as f32 / UNITS, size as f32 / UNITS);
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    let stroke = Stroke { width: STROKE, line_cap: LineCap::Round, ..Stroke::default() };
    for op in ops(icon) {
        match op {
            Op::Fill(path) => pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None),
            Op::Stroke(path) => pixmap.stroke_path(&path, &paint, &stroke, transform, None),
            Op::Erase(path) => {
                let erase = Paint { blend_mode: BlendMode::Clear, ..paint.clone() };
                pixmap.fill_path(&path, &erase, FillRule::Winding, transform, None);
            }
        }
    }
    pixmap.pixels().iter().map(|p| p.alpha()).collect()
}

fn ops(icon: Icon) -> Vec<Op> {
    match icon {
        Icon::Play => vec![Op::Fill(polygon(&[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0)]))],
        Icon::Previous => vec![Op::Fill(rect(5.0, 6.0, 2.0, 12.0)), Op::Fill(polygon(&[(19.0, 6.0), (9.0, 12.0), (19.0, 18.0)]))],
        Icon::Next => vec![Op::Fill(rect(17.0, 6.0, 2.0, 12.0)), Op::Fill(polygon(&[(5.0, 6.0), (15.0, 12.0), (5.0, 18.0)]))],
        Icon::Mute => vec![speaker(), Op::Stroke(line(16.0, 9.0, 21.0, 15.0)), Op::Stroke(line(21.0, 9.0, 16.0, 15.0))],
        Icon::VolumeDown => vec![speaker(), Op::Stroke(line(16.0, 12.0, 21.0, 12.0))],
        Icon::VolumeUp => vec![speaker(), Op::Stroke(line(16.0, 12.0, 21.0, 12.0)), Op::Stroke(line(18.5, 9.5, 18.5, 14.5))],
        Icon::Lock => {
            let mut shackle = PathBuilder::new();
            shackle.move_to(8.0, 11.0);
            shackle.line_to(8.0, 8.0);
            shackle.cubic_to(8.0, 2.7, 16.0, 2.7, 16.0, 8.0);
            shackle.line_to(16.0, 11.0);
            vec![Op::Fill(rect(5.5, 11.0, 13.0, 9.0)), Op::Stroke(shackle.finish().expect("the shackle has points"))]
        }
        Icon::Dim => sun(3.0, 6.0, 7.5),
        Icon::Bright => sun(4.0, 7.0, 10.0),
        Icon::Sleep => vec![Op::Fill(circle(12.0, 12.0, 8.0)), Op::Erase(circle(15.5, 9.0, 7.5))],
    }
}

fn speaker() -> Op {
    Op::Fill(polygon(&[(3.0, 9.0), (7.0, 9.0), (12.0, 5.0), (12.0, 19.0), (7.0, 15.0), (3.0, 15.0)]))
}

fn sun(radius: f32, rays_from: f32, rays_to: f32) -> Vec<Op> {
    let mut ops = vec![Op::Fill(circle(12.0, 12.0, radius))];
    for step in 0..8 {
        let angle = step as f32 * std::f32::consts::FRAC_PI_4;
        let (sin, cos) = angle.sin_cos();
        ops.push(Op::Stroke(line(12.0 + cos * rays_from, 12.0 + sin * rays_from, 12.0 + cos * rays_to, 12.0 + sin * rays_to)));
    }
    ops
}

fn polygon(points: &[(f32, f32)]) -> Path {
    let mut path = PathBuilder::new();
    let (first, rest) = points.split_first().expect("a polygon has points");
    path.move_to(first.0, first.1);
    for &(x, y) in rest {
        path.line_to(x, y);
    }
    path.close();
    path.finish().expect("a polygon has an area")
}

fn line(x1: f32, y1: f32, x2: f32, y2: f32) -> Path {
    let mut path = PathBuilder::new();
    path.move_to(x1, y1);
    path.line_to(x2, y2);
    path.finish().expect("a line has two points")
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Path {
    PathBuilder::from_rect(Rect::from_xywh(x, y, w, h).expect("a positive size"))
}

fn circle(x: f32, y: f32, r: f32) -> Path {
    PathBuilder::from_circle(x, y, r).expect("a positive radius")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 10] =
        [Icon::Previous, Icon::Play, Icon::Next, Icon::Mute, Icon::VolumeDown, Icon::VolumeUp, Icon::Lock, Icon::Dim, Icon::Bright, Icon::Sleep];

    fn inked(icon: Icon, size: u32) -> usize {
        coverage(icon, size).iter().filter(|&&a| a > 128).count()
    }

    #[test]
    fn every_icon_draws_inside_its_square() {
        for icon in ALL {
            let pixels = coverage(icon, 48);
            assert_eq!(pixels.len(), 48 * 48);
            let ink = inked(icon, 48);
            assert!(ink > 48 && ink < 48 * 48 / 2, "{icon:?} inks {ink} pixels");
        }
    }

    #[test]
    fn icons_differ_and_bright_has_more_ink_than_dim() {
        for (i, a) in ALL.iter().enumerate() {
            for b in &ALL[i + 1..] {
                assert_ne!(coverage(*a, 32), coverage(*b, 32), "{a:?} and {b:?}");
            }
        }
        assert!(inked(Icon::Bright, 48) > inked(Icon::Dim, 48));
    }

    #[test]
    fn the_moon_is_a_crescent() {
        let full = inked(Icon::Sleep, 48);
        let disc = (std::f32::consts::PI * 16.0 * 16.0) as usize;
        assert!(full > disc / 5 && full < disc / 2, "{full} of a {disc}-pixel disc");
    }
}
