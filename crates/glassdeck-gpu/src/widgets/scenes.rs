//! Scenes for checking our own driver against this painter: what its shader is given, and the picture
//! this painter draws. `testdata/widgets` holds them, in the format README.md describes. Here they're
//! also drawn with the same shader maths, as desktop GL.

use std::path::PathBuf;

use glassdeck_widget::{Command, Shadow, VectorPath, load_font, rasterised_and_scene};
use serde_json::{Value, json};

use super::tests::{SIZE, color, commands, gradients, groups, paths, shadows};
use super::*;
use crate::gpu_shape::GpuShape;
use crate::offscreen::Offscreen;

const SMALL: (u32, u32) = (160, 120);
/// Textures the desktop shader can read, from unit 2.
const DESKTOP_IMAGES: usize = 8;

struct Scene {
    name: &'static str,
    area: (u32, u32),
    turned: bool,
    /// No bigger than the scene needs, as its pixels are kept in the file. Powers of 2, so texture
    /// coordinates are exact.
    atlas: (u32, u32),
    shapes: Vec<Shape>,
    /// The rasteriser's picture, as premultiplied ARGB, if it can draw this scene
    rasterised: Option<Vec<u32>>,
}

fn scenes() -> Vec<Scene> {
    let drawn = |name, area, turned, atlas, commands: &[Command]| {
        let (mut rasterised, shapes) = rasterised_and_scene(commands, area, &load_font(None).unwrap()).unwrap();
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

/// A premultiplied picture whose every texel differs from its neighbours, and fades from opaque.
fn picture(key: u64, (width, height): (u32, u32), area: Area, radius: f32, clip: Option<(f32, f32)>) -> Shape {
    let texel = |x: u32, y: u32| {
        let alpha = 255 - 160 * (x + y) / (width + height);
        let colour = [255 * x / width, 255 * y / height, if (x / 4 + y / 4).is_multiple_of(2) { 230 } else { 40 }];
        [colour[0] * alpha / 255, colour[1] * alpha / 255, colour[2] * alpha / 255, alpha].map(|c| c as u8)
    };
    let rgba = (0..height).flat_map(|y| (0..width).flat_map(move |x| texel(x, y))).collect();
    Shape::Bitmap { bitmap: Arc::new(Bitmap { key, width, height, rgba }), area, radius, smooth: true, clip }
}

/// What `testdata/widgets` holds for one scene: NAME.json and NAME.bin.
struct Files {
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

/// Gathers what the painter drew a scene from.
struct Export<'a> {
    gl: &'a glow::Context,
    painter: &'a mut ShapePainter,
    area: (u32, u32),
    /// Each with the float4 in `data` that its own start at
    shapes: Vec<(GpuShape, Option<usize>)>,
    data: Vec<f32>,
    /// Their textures and sizes. Layers have no pixels of their own.
    images: Vec<(glow::Texture, (u32, u32), bool)>,
    passes: Vec<Value>,
}

impl Export<'_> {
    /// Passes for the layers in `shapes`, in the order the painter draws them.
    fn layers(&mut self, shapes: &[Shape]) {
        for shape in shapes {
            let Shape::Group { area, effect, shapes: inside } = shape else { continue };
            self.layers(inside);
            let Some(texture) = self.painter.drawn.get(&(std::ptr::from_ref(shape) as usize)).map(|drawn| drawn.texture) else { continue };
            let boxes = layer_boxes(inside, *area, *effect, (0.0, 0.0), self.area).unwrap();
            self.images.push((texture, self.area, true));
            let target = self.images.len() - 1;
            self.pass(inside, Some(target), boxes.drawn_in, false);
        }
    }

    fn pass(&mut self, shapes: &[Shape], target: Option<usize>, [x, y, w, h]: [i32; 4], turned: bool) {
        let first = self.shapes.len();
        for shape in shapes {
            self.shape(shape);
        }
        // GL cuts scissors to the image, but our driver doesn't
        let (width, height) = (self.area.0 as i32, self.area.1 as i32);
        let (left, top, right, bottom) = (x.max(0), y.max(0), (x + w).min(width), (y + h).min(height));
        self.passes.push(json!({
            "target": target,
            "scissor": [left, top, right - left, bottom - top],
            "turned": turned,
            "first_shape": first,
            "shapes": self.shapes.len() - first,
        }));
    }

    fn shape(&mut self, shape: &Shape) {
        let key = std::ptr::from_ref(shape) as usize;
        if let Some(drawn) = self.painter.drawn.get(&key).copied() {
            let image = self.images.iter().position(|(texture, ..)| *texture == drawn.texture).unwrap();
            // Turned and scaled about 0, a unit step is an axis
            let about_zero = Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            let (x, y) = (drawn.effect.place(about_zero, (1.0, 0.0)), drawn.effect.place(about_zero, (0.0, 1.0)));
            let gpu = gpu_shape(&drawn.draw(), drawn.effect.place(drawn.group, (0.0, 0.0)), [x.0, x.1, y.0, y.1], image);
            let (Area { x, y, w, h }, axes) = (drawn.source, gpu.axes);
            for corner in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                let ours = [0, 1].map(|i| gpu.origin[i] + axes[i] * corner.0 + axes[i + 2] * corner.1);
                let theirs = drawn.effect.place(drawn.group, corner);
                assert!((ours[0] - theirs.0).abs() < 1e-3 && (ours[1] - theirs.1).abs() < 1e-3, "{ours:?} isn't {theirs:?}");
            }
            self.shapes.push((gpu, None));
            return;
        }
        let Some((draw, needs)) = self.painter.prepare(shape, (0.0, 0.0)) else { return };
        let size = needs.bitmap.as_ref().map_or((RAMP_SAMPLES as u32, 1), |bitmap| (bitmap.width, bitmap.height));
        let data = needs.data.as_ref().map(|(_, texels)| {
            let start = self.data.len() / 4;
            self.data.extend_from_slice(texels);
            start
        });
        // The painter has drawn this scene, so this only finds where it put things
        let (draw, reads) = self.painter.place(self.gl, draw, &needs).unwrap();
        let image = reads.image.map_or(0, |read| {
            self.images.iter().position(|(texture, ..)| *texture == read).unwrap_or_else(|| {
                self.images.push((read, size, false));
                self.images.len() - 1
            })
        });
        self.shapes.push((gpu_shape(&draw, (0.0, 0.0), [1.0, 0.0, 0.0, 1.0], image), data));
    }

    fn files(self, reference: &[u8]) -> Files {
        let data_at = self.shapes.len() * size_of::<GpuShape>();
        let mut bin = Vec::new();
        for (shape, data) in &self.shapes {
            let shape = GpuShape { data: data.map_or(0, |start| (data_at + start * 16) as u64), ..*shape };
            // SAFETY: GpuShape is repr(C) with no padding of its own, so all its bytes are initialised.
            bin.extend_from_slice(unsafe { std::slice::from_raw_parts(std::ptr::from_ref(&shape).cast(), size_of::<GpuShape>()) });
        }
        bin.extend_from_slice(bytes_of(&self.data));
        let buffer_bytes = bin.len();
        let images: Vec<Value> = self
            .images
            .iter()
            .map(|&(texture, (w, h), layer)| {
                let offset = (!layer).then_some(bin.len());
                if !layer {
                    bin.extend(read_texture(self.gl, texture, (w, h)));
                }
                json!({ "size": [w, h], "offset": offset })
            })
            .collect();
        let json = json!({
            "area": [self.area.0, self.area.1],
            "buffer_bytes": buffer_bytes,
            "images": images,
            "passes": self.passes,
            "reference_offset": bin.len(),
        });
        bin.extend_from_slice(reference);
        Files { json, bin }
    }
}

fn gpu_shape(draw: &Draw, origin: (f32, f32), axes: [f32; 4], image: usize) -> GpuShape {
    GpuShape {
        local: draw.quad,
        axes,
        origin: [origin.0, origin.1],
        kind: draw.kind,
        paint_kind: draw.paint_kind,
        a: draw.a,
        b: draw.b,
        first: draw.first,
        second: draw.second,
        paint: draw.paint,
        colour_at: draw.colour_at,
        data: 0,
        image: image as u32,
        padding: 0,
    }
}

fn read_texture(gl: &glow::Context, texture: glow::Texture, (w, h): (u32, u32)) -> Vec<u8> {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the offscreen context is current, and the texture is live and this size.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.get_tex_image(glow::TEXTURE_2D, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
    }
    rgba
}

/// The framebuffer's pixels, first row first, as premultiplied RGBA.
fn read_framebuffer(gl: &glow::Context, framebuffer: glow::Framebuffer, (w, h): (u32, u32)) -> Vec<u8> {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the offscreen context is current, and the framebuffer is live and this size.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
        assert_eq!(gl.get_error(), glow::NO_ERROR);
    }
    rgba
}

fn clear(gl: &glow::Context, framebuffer: glow::Framebuffer) {
    // SAFETY: the offscreen context is current and the framebuffer is live.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

fn export(scene: &Scene) -> Files {
    let offscreen = Offscreen::new(scene.area).unwrap();
    let gl = &offscreen.gl;
    let mut painter = ShapePainter::with_colour_atlas(gl, scene.atlas).unwrap();
    let atlas = painter.colours.texture();
    let (w, h) = scene.atlas;
    // SAFETY: the offscreen context is current. A new atlas's pixels are undefined, but they're kept in
    // the file.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(atlas));
        let blank = vec![0u8; (w * h * 4) as usize];
        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&blank)));
    }
    clear(gl, offscreen.framebuffer());
    let (width, height) = (scene.area.0 as i32, scene.area.1 as i32);
    let target = Target { framebuffer: Some(offscreen.framebuffer()), viewport: [0, 0, width, height], clip: None, area: scene.area, turned: scene.turned };
    painter.draw(gl, &scene.shapes, (0.0, 0.0), &target).unwrap();
    let reference = read_framebuffer(gl, offscreen.framebuffer(), scene.area);

    let mut export = Export { gl, painter: &mut painter, area: scene.area, shapes: Vec::new(), data: Vec::new(), images: vec![(atlas, scene.atlas, false)], passes: Vec::new() };
    export.layers(&scene.shapes);
    export.pass(&scene.shapes, None, [0, 0, width, height], scene.turned);
    export.files(&reference)
}

/// Draws a scene from its files, with the same maths as our own driver's shader, in desktop GL.
fn drawn_by_the_slang_shader(files: &Files) -> Vec<u8> {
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
fn difference(ours: &[u8], theirs: &[u8], limit: u8) -> (usize, u8) {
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
