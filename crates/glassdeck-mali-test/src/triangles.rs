//! Draws triangles off-screen and checks every pixel. Their corners are on whole pixels, so which
//! pixel centres they cover can be worked out exactly.

use std::time::Instant;

use anyhow::{Context, Result};
use glassdeck_mali::Kbase;
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;

use crate::checks::{HEIGHT, WIDTH};
use crate::painter::{BACKGROUND, Expected, Painter, Scene};

const LINKED_FRAMES: u8 = 40;
const FIRST_LINKED_ATOM: u8 = 20;
const BLENDED_ATOM: u8 = 150;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

#[derive(Clone, Copy)]
struct Corner {
    at: [i32; 2],
    colour: [f32; 4],
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/triangle.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.frag.bin"),
    )?;
    let mut painter = Painter::new(gpu, program, None)?;

    let corners = [[20, 10], [170, 30], [60, 110]];
    let half_green = [1.0, 0.5, 1.0, 1.0];
    let tint = [0.2, 0.8, 0.6, 1.0];
    painter.draw(&scene(&corners.map(|at| Corner { at, colour: half_green }), tint), 7)?;
    let flat = Expected::Drawn { colour: [51.0, 102.0, 153.0, 255.0], tolerance: 0.5 };
    painter
        .check(|centre| match weights(corners, centre) {
            Some(weights) if weights.contains(&0.0) => Expected::Either,
            Some(_) => flat,
            None => Expected::Background,
        })
        .context("drawing one triangle")?;
    println!("milestone 3, one triangle: PASS");

    let colours = [RED, GREEN, BLUE];
    let blended: [Corner; 3] =
        std::array::from_fn(|i| Corner { at: corners[i], colour: colours[i] });
    painter.draw(&scene(&blended, WHITE), 9)?;
    painter
        .check(|centre| match weights(corners, centre) {
            Some(weights) if weights.contains(&0.0) => Expected::Either,
            Some([r, g, b]) => Expected::Drawn {
                colour: [r, g, b, 1.0].map(|channel| channel * 255.0),
                tolerance: 1.5,
            },
            None => Expected::Background,
        })
        .context("blending a triangle's corner colours")?;
    println!("milestone 3, colours across a triangle: PASS");

    let rectangle = Rectangle { min: [33, 17], max: [150, 101], colour: WHITE };
    painter.draw(&scene(&rectangle.corners(), tint), 11)?;
    let colour = [51.0, 204.0, 153.0, 255.0];
    painter
        .check(|centre| match rectangle.covers(centre) {
            true => Expected::Drawn { colour, tolerance: 0.5 },
            false => Expected::Background,
        })
        .context("drawing two triangles as a rectangle")?;
    println!("milestone 3, two triangles with no gap: PASS");

    let started = Instant::now();
    let mirrored = corners.map(|[x, y]| [WIDTH as i32 - x, y]);
    for frame in 0..LINKED_FRAMES {
        let corners = if frame % 2 == 0 { corners } else { mirrored };
        let atom = FIRST_LINKED_ATOM + frame * 3;
        painter
            .draw_linked(
                &scene(&corners.map(|at| Corner { at, colour: half_green }), tint),
                atom,
                |centre| match weights(corners, centre) {
                    Some(weights) if weights.contains(&0.0) => Expected::Either,
                    Some(_) => flat,
                    None => Expected::Background,
                },
            )
            .with_context(|| format!("drawing linked frame {frame}"))?;
    }
    println!("{LINKED_FRAMES} linked frames, with their checks, took {:?}", started.elapsed());
    println!("milestone 4, linked jobs: PASS");

    painter.blending = Blending::Premultiplied;
    let corners: Vec<Corner> = BLENDED.iter().flat_map(Rectangle::corners).collect();
    painter
        .draw_linked(&scene(&corners, WHITE), BLENDED_ATOM, |centre| {
            let covering = BLENDED.iter().filter(|rectangle| rectangle.covers(centre));
            match covering.clone().next() {
                None => Expected::Background,
                Some(_) => Expected::Drawn {
                    colour: covering.fold(BACKGROUND.map(f32::from), Rectangle::over),
                    tolerance: 1.0,
                },
            }
        })
        .context("blending rectangles")?;
    println!("milestone 4, blending: PASS");
    Ok(())
}

struct Rectangle {
    min: [i32; 2],
    max: [i32; 2],
    /// Premultiplied
    colour: [f32; 4],
}

/// Overlapping, and drawn in this order in one draw.
const BLENDED: [Rectangle; 5] = [
    Rectangle { min: [20, 10], max: [120, 80], colour: [0.5, 0.25, 0.0, 0.5] },
    Rectangle { min: [70, 40], max: [180, 110], colour: [0.0, 0.2, 0.6, 0.75] },
    // Opaque, then one that only adds light, then one that does nothing
    Rectangle { min: [90, 30], max: [130, 100], colour: [1.0, 0.8, 0.2, 1.0] },
    Rectangle { min: [10, 60], max: [110, 90], colour: [0.2, 0.0, 0.1, 0.0] },
    Rectangle { min: [5, 5], max: [190, 115], colour: [0.0; 4] },
];

impl Rectangle {
    fn corners(&self) -> [Corner; 6] {
        let ([left, top], [right, bottom]) = (self.min, self.max);
        [
            [left, top],
            [right, top],
            [left, bottom],
            [left, bottom],
            [right, top],
            [right, bottom],
        ]
        .map(|at| Corner { at, colour: self.colour })
    }

    fn covers(&self, point: [f32; 2]) -> bool {
        (0..2).all(|i| (self.min[i] as f32..self.max[i] as f32).contains(&point[i]))
    }

    /// It over `below`, whose channels are from 0 to 255, rounded as the target stores it.
    fn over(below: [f32; 4], rectangle: &Self) -> [f32; 4] {
        let [.., alpha] = rectangle.colour;
        std::array::from_fn(|i| {
            (rectangle.colour[i] * 255.0 + below[i] * (1.0 - alpha)).min(255.0).round()
        })
    }
}

fn scene(corners: &[Corner], tint: [f32; 4]) -> Scene {
    Scene {
        vertices: corners.len() as u32,
        data: corners.iter().flat_map(vertex_words).collect(),
        root: tint.map(f32::to_bits),
    }
}

/// A vertex as `triangle.slang` reads it, in clip space, where -1 is the left and top.
fn vertex_words(corner: &Corner) -> [u32; 6] {
    let [x, y] = corner.at.map(|side| side as f32);
    let [r, g, b, a] = corner.colour;
    [x / WIDTH as f32 * 2.0 - 1.0, y / HEIGHT as f32 * 2.0 - 1.0, r, g, b, a].map(f32::to_bits)
}

/// How much each corner counts towards `point`, or `None` if it's outside the triangle. One is
/// exactly 0 on an edge: every number here is a multiple of 0.5 until the division.
fn weights([a, b, c]: [[i32; 2]; 3], point: [f32; 2]) -> Option<[f32; 3]> {
    let [a, b, c] = [a, b, c].map(|corner| corner.map(|side| side as f32));
    let cross = |from: [f32; 2], to: [f32; 2], at: [f32; 2]| {
        (to[0] - from[0]) * (at[1] - from[1]) - (to[1] - from[1]) * (at[0] - from[0])
    };
    let area = cross(a, b, c);
    let weights = [cross(b, c, point), cross(c, a, point), cross(a, b, point)];
    let weights = weights.map(|weight| weight / area);
    weights.iter().all(|&weight| weight >= 0.0).then_some(weights)
}
