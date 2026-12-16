//! Scenes for checking Murrine against this painter: what its shader is given, and the picture
//! this painter draws. `testdata/widgets` holds them, as `write_the_scenes` writes them. Here they're
//! also drawn with the same shader maths, as desktop GL.

use std::path::PathBuf;

use glassdeck_widget::{Command, Shadow, VectorPath, built_in_font, rasterised_and_scene};
use serde_json::{Value, json};

use super::tests::{SIZE, color, commands, gradients, groups, paths, shadows};
use super::*;
use crate::gpu_shape::GpuShape;
use crate::offscreen::Offscreen;
use super::plan::{self, Destination, Image, Plan, Planner};
use super::rect::Rect;

const SMALL: (u32, u32) = (160, 120);
/// Textures the desktop shader can read, from unit 2.
const DESKTOP_IMAGES: usize = 8;

pub(super) struct Scene {
    pub(super) name: &'static str,
    pub(super) area: (u32, u32),
    pub(super) turned: bool,
    /// No bigger than the scene needs, as its pixels are kept in the file. Powers of 2, so texture
    /// coordinates are exact.
    atlas: (u32, u32),
    pub(super) shapes: Vec<Shape>,
    /// The rasteriser's picture, as premultiplied ARGB, if it can draw this scene
    rasterised: Option<Vec<u32>>,
}

pub(super) fn scenes() -> Vec<Scene> {
    let drawn = |name, area, turned, atlas, commands: &[Command]| {
        let (mut rasterised, shapes) = rasterised_and_scene(commands, area, built_in_font()).unwrap();
        if turned {
            rasterised.reverse();
        }
        Scene { name, area, turned, atlas, shapes, rasterised: Some(rasterised) }
    };
    let mut turned = drawn("turned", SMALL, true, (512, 64), &turned_commands());
    turned.shapes.insert(1, picture(4, (32, 32), Area { x: 120.0, y: 80.0, w: 32.0, h: 32.0 }, 6.0, None));
    turned.rasterised = None;
    // Unmoved, four pixel centres are exactly on corners of a path's outline. Coverage jumps there, so
    // a GPU's rounding would decide it.
    let paths: Vec<Command> = paths().into_iter().map(|command| command.translated((0.25, 0.125))).collect();
    vec![
        drawn("commands", SIZE, false, (256, 64), &commands()),
        drawn("paths", SIZE, false, (16, 16), &paths),
        drawn("gradients", SIZE, false, (512, 32), &gradients()),
        drawn("shadows", SIZE, false, (16, 16), &shadows()),
        drawn("groups", SIZE, false, (128, 64), &groups()),
        drawn("overlaps", SMALL, false, (512, 32), &overlaps()),
        Scene { name: "images", area: SMALL, turned: false, atlas: (64, 64), shapes: images(), rasterised: None },
        Scene { name: "sprites", area: SMALL, turned: false, atlas: (32, 32), shapes: sprites(), rasterised: None },
        turned,
    ]
}

fn path(data: &str) -> Arc<VectorPath> {
    Arc::new(VectorPath::from_svg(data, None).unwrap())
}

/// Arcs of every sweep, strokes on gradients and on nothing, graphs with and without a fill, a
/// gradient on a path with a hole, and translucent shapes over each other.
fn overlaps() -> Vec<Command> {
    let rect = |x, y, w, h, fill: Option<Paint>, stroke| Command::Rect { area: Area { x, y, w, h }, fill, stroke, radius: 8.0, shadow: None };
    let arc = |cx, cy, r, from, to, width, color| Command::Arc { cx, cy, r, from, to, width, color };
    let graph = |values: Vec<f32>, area, fill| Command::Graph { values, area, color: color(255, 255, 255, 180), fill, min: None, max: None };
    vec![
        rect(4.25, 4.75, 90.0, 50.0, Some(Paint::Linear { colors: vec![color(255, 122, 0, 255), color(40, 90, 200, 128)], angle: 135.0 }), Some((color(255, 255, 255, 160), 3.0))),
        rect(60.0, 30.0, 90.0, 60.0, Some(Paint::Radial { colors: vec![color(62, 207, 142, 200), color(229, 72, 77, 90)] }), Some((color(0, 0, 0, 255), 1.0))),
        rect(20.3, 60.6, 50.0, 40.0, None, Some((color(106, 168, 255, 200), 4.5))),
        arc(30.0, 30.0, 18.0, 0.0, 360.0, 5.0, color(255, 209, 102, 200)),
        arc(80.5, 40.25, 20.0, 200.0, -60.0, 8.0, color(255, 255, 255, 128)),
        arc(120.0, 60.0, 22.0, 300.0, 420.0, 6.0, color(229, 72, 77, 255)),
        arc(120.0, 60.0, 12.0, -170.0, -10.0, 1.0, color(255, 255, 255, 255)),
        arc(140.0, 20.0, 8.0, 45.0, 45.0, 6.0, color(255, 209, 102, 255)),
        graph(vec![0.0, 1.0, 0.2, 0.9, 0.1], Area { x: 10.5, y: 70.0, w: 60.0, h: 40.0 }, Some(color(106, 168, 255, 100))),
        graph(vec![1.0, 0.0], Area { x: 80.0, y: 90.0, w: 70.0, h: 20.0 }, None),
        Command::Path {
            path: path("M0 0 H60 V50 H0 Z M15 10 V40 H45 V10 Z"),
            area: Area { x: 85.0, y: 62.0, w: 60.0, h: 50.0 },
            fill: Some(Paint::Radial { colors: vec![color(255, 255, 255, 220), color(40, 90, 200, 160)] }),
            stroke: None,
        },
    ]
}

fn turned_commands() -> Vec<Command> {
    let text = |text: &str, x, y, size| Command::Text { text: text.into(), x, y, size, color: color(255, 255, 255, 255), align: glassdeck_widget::Align::Left, fit: None, font: None };
    let gradient = Paint::Linear { colors: vec![color(255, 122, 0, 255), color(255, 209, 102, 128)], angle: 30.0 };
    vec![
        Command::Rect {
            area: Area { x: 8.0, y: 8.0, w: 80.0, h: 40.0 },
            fill: Some(gradient.clone()),
            stroke: None,
            radius: 8.0,
            shadow: Some(Shadow { color: color(0, 0, 0, 200), blur: 8.0, offset: (2.0, 3.0) }),
        },
        text("12:34", 12.0, 14.0, 18.0),
        Command::Graph { values: vec![0.1, 0.8, 0.3, 1.0], area: Area { x: 8.0, y: 80.0, w: 60.0, h: 30.0 }, color: color(62, 207, 142, 255), fill: Some(color(62, 207, 142, 90)), min: None, max: None },
        Command::Group {
            area: Area { x: 80.0, y: 40.0, w: 60.0, h: 40.0 },
            effect: Effect { alpha: 0.6, rotate: 25.0, scale: 1.3, clip: true },
            commands: vec![
                Command::Rect { area: Area { x: 84.0, y: 44.0, w: 60.0, h: 30.0 }, fill: Some(gradient), stroke: Some((color(255, 255, 255, 255), 2.0)), radius: 6.0, shadow: None },
                Command::Path { path: path("M0 30 L15 0 L30 30 Z"), area: Area { x: 90.0, y: 46.0, w: 30.0, h: 30.0 }, fill: Some(color(229, 72, 77, 200).into()), stroke: None },
                text("Up", 100.0, 48.0, 14.0),
            ],
        },
    ]
}

/// Pictures in the atlas and in textures of their own, drawn in turn: scaled up and down, with round
/// corners, cut at the sides, and over each other.
fn images() -> Vec<Shape> {
    let (atlas, wide, tall) = ((24, 24), (96, 40), (40, 96));
    let tint = |x, y, w, h, color: Color| Shape::Rect { area: Area { x, y, w, h }, fill: Some(color.into()), stroke: None, radius: 6.0 };
    vec![
        picture(1, wide, Area { x: 4.0, y: 4.0, w: 80.0, h: 33.0 }, 8.0, None),
        picture(2, atlas, Area { x: 60.25, y: 20.25, w: 60.0, h: 48.0 }, 0.0, None),
        picture(3, tall, Area { x: 100.0, y: 10.0, w: 50.0, h: 100.0 }, 12.0, Some((108.25, 139.75))),
        tint(30.0, 30.0, 90.0, 40.0, color(40, 90, 200, 90)),
        picture(2, atlas, Area { x: 10.0, y: 80.0, w: 24.0, h: 24.0 }, 0.0, None),
        picture(1, wide, Area { x: 30.0, y: 60.0, w: 96.0, h: 40.0 }, 20.0, Some((40.25, 160.0))),
        picture(3, tall, Area { x: 70.25, y: 60.25, w: 20.0, h: 48.0 }, 0.0, None),
    ]
}

/// A sprite sheet of 2x2 cells, each 8x8 with every texel different, padded with a copy of each cell's
/// edge as sprite sheets are. Its cells drawn scaled up and down, with round corners and cut at the sides,
/// and by each filter. Nearest's areas start off the pixel grid so no pixel's centre is on a texel's edge.
fn sprites() -> Vec<Shape> {
    let (cell, step) = (8, 10);
    let texel = |x: u32, y: u32| {
        let (index, x, y) = (y / step * 2 + x / step, (x % step).saturating_sub(1).min(cell - 1), (y % step).saturating_sub(1).min(cell - 1));
        [255 * x / cell, 255 * y / cell, 60 * index + 40, 255 - 30 * index].map(|c| c as u8)
    };
    let premultiplied = |[r, g, b, a]: [u8; 4]| [r, g, b].map(|c| (u32::from(c) * u32::from(a) / 255) as u8).into_iter().chain([a]);
    let rgba = (0..2 * step).flat_map(|y| (0..2 * step).flat_map(move |x| premultiplied(texel(x, y)))).collect();
    let sheet = Arc::new(Bitmap { key: 5, width: 2 * step, height: 2 * step, pixels: Pixels::Rgba(rgba) });
    let filtered = |index: u32, area, radius, clip, filter| {
        let part = BitmapPart { x: index % 2 * step + 1, y: index / 2 * step + 1, w: cell, h: cell };
        Shape::Bitmap { bitmap: Arc::clone(&sheet), part: Some(part), area, radius, filter, clip, tint: None }
    };
    let sprite = |index, area, radius, clip| filtered(index, area, radius, clip, Filter::Linear);
    vec![
        sprite(0, Area { x: 4.0, y: 4.0, w: 48.0, h: 48.0 }, 0.0, None),
        sprite(3, Area { x: 60.25, y: 8.25, w: 40.0, h: 56.0 }, 10.0, None),
        sprite(1, Area { x: 108.0, y: 4.0, w: 48.0, h: 48.0 }, 0.0, Some((116.25, 150.75))),
        sprite(2, Area { x: 10.25, y: 70.25, w: 12.0, h: 12.0 }, 0.0, None),
        sprite(2, Area { x: 40.0, y: 70.0, w: 6.0, h: 6.0 }, 0.0, None),
        filtered(1, Area { x: 60.1, y: 70.1, w: 27.0, h: 27.0 }, 0.0, None, Filter::Nearest),
        filtered(3, Area { x: 100.0, y: 70.0, w: 27.0, h: 27.0 }, 6.0, None, Filter::Pixel),
    ]
}

/// A premultiplied picture whose every texel differs from its neighbours, and fades from opaque.
pub(super) fn picture(key: u64, (width, height): (u32, u32), area: Area, radius: f32, clip: Option<(f32, f32)>) -> Shape {
    let texel = |x: u32, y: u32| {
        let alpha = 255 - 160 * (x + y) / (width + height);
        let colour = [255 * x / width, 255 * y / height, if (x / 4 + y / 4).is_multiple_of(2) { 230 } else { 40 }];
        [colour[0] * alpha / 255, colour[1] * alpha / 255, colour[2] * alpha / 255, alpha].map(|c| c as u8)
    };
    let rgba = (0..height).flat_map(|y| (0..width).flat_map(move |x| texel(x, y))).collect();
    Shape::Bitmap { bitmap: Arc::new(Bitmap { key, width, height, pixels: Pixels::Rgba(rgba) }), part: None, area, radius, filter: Filter::Linear, clip, tint: None }
}

/// What `testdata/widgets` holds for one scene: NAME.json and NAME.bin.
pub(super) struct Files {
    json: Value,
    bin: Vec<u8>,
}

impl Files {
    fn path(name: &str, extension: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/widgets").join(format!("{name}.{extension}"))
    }

    fn read(name: &str) -> Self {
        let json = std::fs::read_to_string(Self::path(name, "json")).unwrap();
        Self { json: serde_json::from_str(&json).unwrap(), bin: std::fs::read(Self::path(name, "bin")).unwrap() }
    }

    fn write(&self, name: &str) {
        std::fs::write(Self::path(name, "json"), serde_json::to_string_pretty(&self.json).unwrap() + "\n").unwrap();
        std::fs::write(Self::path(name, "bin"), &self.bin).unwrap();
    }

    fn area(&self) -> (u32, u32) {
        let [w, h] = numbers(&self.json["area"]);
        (w, h)
    }

    fn reference(&self) -> &[u8] {
        &self.bin[number(&self.json["reference_offset"]) as usize..]
    }
}

fn number(value: &Value) -> u32 {
    value.as_u64().unwrap().try_into().unwrap()
}

fn numbers<const N: usize>(value: &Value) -> [u32; N] {
    let numbers: Vec<u32> = value.as_array().unwrap().iter().map(number).collect();
    numbers.try_into().unwrap()
}

pub(super) fn files(plan: &Plan, atlas: (u32, u32), reference: &[u8]) -> Files {
    let mut bin = Vec::new();
    for shape in &plan.shapes {
        // SAFETY: GpuShape is repr(C) with no padding of its own, so all its bytes are initialised.
        bin.extend_from_slice(unsafe { std::slice::from_raw_parts(std::ptr::from_ref(shape).cast(), size_of::<GpuShape>()) });
    }
    bin.extend_from_slice(bytes_of(&plan.data));
    let buffer_bytes = bin.len();
    let images: Vec<Value> = plan
        .images
        .iter()
        .map(|image| {
            let ((w, h), pixels) = match *image {
                Image::Atlas => (atlas, Some(atlas_pixels(plan, atlas))),
                Image::Own { key, size, .. } => {
                    let upload = plan.uploads.iter().find(|upload| upload.into == Destination::Own { key }).unwrap();
                    let Pixels::Rgba(rgba) = &upload.pixels else { panic!("the files only have RGBA pictures") };
                    (size, Some(rgba.clone()))
                }
                Image::Layer => (plan.area, None),
            };
            let offset = pixels.as_ref().map(|_| bin.len());
            bin.extend(pixels.unwrap_or_default());
            json!({ "size": [w, h], "offset": offset })
        })
        .collect();
    let passes: Vec<Value> = plan
        .passes
        .iter()
        .map(|pass| {
            let [draw] = pass.draws[..] else { panic!("the files only have passes with one draw") };
            let Rect { x, y, w, h } = draw.scissor;
            json!({ "target": pass.layer, "scissor": [x, y, w, h], "turned": pass.turned, "first_shape": draw.first, "shapes": draw.count })
        })
        .collect();
    let json = json!({
        "area": [plan.area.0, plan.area.1],
        "buffer_bytes": buffer_bytes,
        "images": images,
        "passes": passes,
        "reference_offset": bin.len(),
    });
    bin.extend_from_slice(reference);
    Files { json, bin }
}

/// A transparent atlas with a plan's uploads in it
fn atlas_pixels(plan: &Plan, (width, height): (u32, u32)) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for upload in &plan.uploads {
        let Destination::Atlas { x, y } = upload.into else { continue };
        let row = upload.size.0 as usize * 4;
        let Pixels::Rgba(rgba_in) = &upload.pixels else { panic!("the atlas only holds RGBA") };
        for (line, pixels) in (y..).zip(rgba_in.chunks(row)) {
            let start = ((line * width + x) * 4) as usize;
            rgba[start..start + row].copy_from_slice(pixels);
        }
    }
    rgba
}

/// The framebuffer's pixels, first row first, as premultiplied RGBA.
pub(super) fn read_framebuffer(gl: &glow::Context, framebuffer: glow::Framebuffer, (w, h): (u32, u32)) -> Vec<u8> {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the offscreen context is current, and the framebuffer is live and this size.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
        assert_eq!(gl.get_error(), glow::NO_ERROR);
    }
    rgba
}

pub(super) fn clear(gl: &glow::Context, framebuffer: glow::Framebuffer) {
    // SAFETY: the offscreen context is current and the framebuffer is live.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// What `Planner` makes of the scene, and the GL painter's picture of it
fn export(scene: &Scene) -> Files {
    let offscreen = Offscreen::new(scene.area).unwrap();
    let gl = &offscreen.gl;
    let mut painter = ShapePainter::with_colour_atlas(gl, scene.atlas).unwrap();
    clear(gl, offscreen.framebuffer());
    let (width, height) = (scene.area.0 as i32, scene.area.1 as i32);
    let target = Target { framebuffer: Some(offscreen.framebuffer()), viewport: [0, 0, width, height], clip: None, area: scene.area, turned: scene.turned };
    painter.draw(gl, &scene.shapes, (0.0, 0.0), &target).unwrap();
    let reference = read_framebuffer(gl, offscreen.framebuffer(), scene.area);

    let all = Rect::of_size(scene.area);
    let shapes = plan::Scene { shapes: &scene.shapes, origin: (0.0, 0.0), clip: all };
    let plan = Planner::with_colour_atlas(scene.atlas).plan(&[shapes], &[all], scene.area, scene.turned);
    files(&plan, scene.atlas, &reference)
}

/// Draws a scene from its files, with the same maths as Murrine's shader, in desktop GL.
pub(super) fn drawn_by_the_slang_shader(files: &Files) -> Vec<u8> {
    let area = files.area();
    let offscreen = Offscreen::new(area).unwrap();
    let gl = &offscreen.gl;
    let images = files.json["images"].as_array().unwrap();
    assert!(images.len() <= DESKTOP_IMAGES);
    // SAFETY: the offscreen context is current, every object is checked, and the files' offsets are
    // checked by slicing.
    unsafe {
        let program = link(
            gl,
            include_str!("../../../../native/glassdeck-shaderc/compiled/desktop/widgets.vert.glsl"),
            include_str!("../../../../native/glassdeck-shaderc/compiled/desktop/widgets.frag.glsl"),
        )
        .unwrap();
        let textures: Vec<glow::Texture> = images
            .iter()
            .map(|image| {
                let [w, h] = numbers(&image["size"]);
                let blank = vec![0u8; (w * h * 4) as usize];
                let pixels = match &image["offset"] {
                    Value::Null => &blank[..],
                    offset => &files.bin[number(offset) as usize..][..blank.len()],
                };
                let texture = gl.create_texture().unwrap();
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(pixels)));
                for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::LINEAR as i32);
                }
                for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
                }
                texture
            })
            .collect();

        let scene = gl.create_buffer().unwrap();
        gl.bind_buffer_base(glow::SHADER_STORAGE_BUFFER, 1, Some(scene));
        gl.buffer_data_u8_slice(glow::SHADER_STORAGE_BUFFER, &files.bin[..number(&files.json["buffer_bytes"]) as usize], glow::STATIC_DRAW);
        let uniforms = gl.create_buffer().unwrap();
        gl.bind_buffer_base(glow::UNIFORM_BUFFER, 0, Some(uniforms));
        gl.bind_vertex_array(Some(gl.create_vertex_array().unwrap()));
        gl.use_program(Some(program));
        gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        clear(gl, offscreen.framebuffer());

        for pass in files.json["passes"].as_array().unwrap() {
            let target = pass["target"].as_u64().map(|target| textures[target as usize]);
            let framebuffer = if let Some(layer) = target {
                let framebuffer = gl.create_framebuffer().unwrap();
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(layer), 0);
                assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
                framebuffer
            } else {
                offscreen.framebuffer()
            };
            for (unit, &texture) in (2..).zip(&textures) {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, (Some(texture) != target).then_some(texture));
            }
            let mut root: Vec<u8> = [area.0 as f32, area.1 as f32].iter().flat_map(|side| side.to_le_bytes()).collect();
            root.extend(u32::from(pass["turned"].as_bool().unwrap()).to_le_bytes());
            root.extend(number(&pass["first_shape"]).to_le_bytes());
            gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, &root, glow::STREAM_DRAW);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.viewport(0, 0, area.0 as i32, area.1 as i32);
            let [x, y, w, h] = numbers(&pass["scissor"]).map(|side: u32| side as i32);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x, y, w, h);
            gl.enable(glow::BLEND);
            gl.draw_arrays(glow::TRIANGLES, 0, 6 * number(&pass["shapes"]) as i32);
        }
    }
    read_framebuffer(gl, offscreen.framebuffer(), area)
}

/// How many pixels have a channel that's further out than `limit`, and the furthest any is.
pub(super) fn difference(ours: &[u8], theirs: &[u8], limit: u8) -> (usize, u8) {
    assert_eq!(ours.len(), theirs.len());
    let furthest = |(a, b): (&[u8; 4], &[u8; 4])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    let furthest: Vec<u8> = ours.as_chunks::<4>().0.iter().zip(theirs.as_chunks::<4>().0).map(furthest).collect();
    (furthest.iter().filter(|&&out| out > limit).count(), furthest.iter().copied().max().unwrap())
}

#[test]
#[ignore = "writes testdata/widgets"]
fn write_the_scenes() {
    for scene in scenes() {
        export(&scene).write(scene.name);
    }
}

/// The references can differ a little on another GPU, so only their size is checked exactly.
#[test]
fn the_scenes_are_up_to_date() {
    for scene in scenes() {
        let (now, kept) = (export(&scene), Files::read(scene.name));
        let reference = number(&now.json["reference_offset"]) as usize;
        let current = now.json == kept.json && now.bin[..reference] == kept.bin[..reference] && now.bin.len() == kept.bin.len();
        assert!(current, "{} changed: cargo test -p glassdeck-gpu --lib write_the_scenes -- --ignored", scene.name);
    }
}

/// From the kept files, so this also checks that they hold everything a scene needs.
#[test]
fn the_slang_shader_draws_what_the_painter_draws() {
    for scene in scenes() {
        let files = Files::read(scene.name);
        let ours = drawn_by_the_slang_shader(&files);
        let (wrong, furthest) = difference(&ours, files.reference(), 1);
        println!("{}: {wrong} pixels are out by more than 1, at most {furthest}", scene.name);
        assert!(files.reference().iter().any(|&channel| channel != 0), "{} is blank", scene.name);
        assert_eq!(wrong, 0, "{}: the furthest is out by {furthest}", scene.name);
    }
}

/// The two smooth edges differently, so only pixels further out than that count, as in `tests`.
#[test]
fn the_references_are_close_to_the_rasterisers() {
    for scene in scenes() {
        let Some(rasterised) = &scene.rasterised else { continue };
        let cpu: Vec<u8> = rasterised.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
        let (far, furthest) = difference(&cpu, Files::read(scene.name).reference(), 48);
        println!("{}: {far} pixels are out by more than 48, at most {furthest}", scene.name);
        assert!(far * 100 < cpu.len() / 4, "{}: {far} pixels are far out", scene.name);
    }
}
