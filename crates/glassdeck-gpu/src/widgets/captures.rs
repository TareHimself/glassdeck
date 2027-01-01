//! What the widgets in `content/widgets/` draw with made-up data, and scenes with what they don't use: groups,
//! and a picture too big for the atlas. They're kept in `testdata/captures`, so the same shapes can be
//! drawn here and on the keyboard, in the format `write_the_captures` and `write_the_stack` write.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use glassdeck_luau::LiveName;
use glassdeck_luau::messages::read_messages;
use glassdeck_luau::placement::{PlacedWidget, Placement};
use glassdeck_messages::{Shape as Carries, Value as Carried, encode};
use glassdeck_package::pack_folder;
use glassdeck_widget::PackageScript;
use glassdeck_widget::{Drawing, Drawn, Installed, Instance, LiveCache, built_in_font};
use serde_json::{Value, json};

use super::plan::{Planner, Scene};
use super::rect::Rect;
use super::scenes::{clear, difference, drawn_by_the_slang_shader, files, picture, read_framebuffer, scenes};
use super::*;
use crate::offscreen::Offscreen;

const NAMES: [&str; 9] = ["clock", "cpu-meter", "now-playing", "pomodoro", "weather", "world-clock", "groups", "turned", "wide"];
/// Space round each widget, so shapes are drawn away from the picture's corner
const ORIGIN: (u32, u32) = (9, 6);

/// Area, origin, turned and shapes
type Capture = ((u32, u32), (f32, f32), bool, Vec<Shape>);

/// Size, turned, and captures from the bottom one to the top, each with where its top left goes
type Stack = ((u32, u32), bool, Vec<(String, (u32, u32))>);

fn stack() -> Stack {
    let captures = [("weather", (10, 10)), ("now-playing", (180, 120)), ("cpu-meter", (30, 170)), ("clock", (250, 40)), ("groups", (300, 200)), ("pomodoro", (120, 60))];
    ((640, 400), true, captures.map(|(name, at)| (name.to_owned(), at)).to_vec())
}

struct Sample {
    name: &'static str,
    size: (u32, u32),
    turned: bool,
    messages: Vec<(&'static str, Value)>,
}

fn samples() -> Vec<Sample> {
    let sample = |name, size, messages| Sample { name, size, turned: false, messages };
    let day = |day: &str, high: f64, low: f64| json!({ "day": day, "high": high, "low": low });
    let usage = |i: i32| {
        let i = f64::from(i);
        ("usage", json!({ "cpu": 45.0 + 40.0 * (i * 0.4).sin(), "memory": 60.0 + i * 0.3 }))
    };
    let levels: Vec<f64> = (0..20).map(|band| 0.5 + 0.45 * (f64::from(band) * 0.9).sin()).collect();
    let track = json!({ "title": "A song whose title is far too long to fit", "artist": "The Test Patterns", "playing": true, "position": 83.0, "duration": 245.0 });
    let mut playing = vec![("nowPlaying", json!({ "track": track }))];
    playing.extend((0..10).map(|_| ("bands", json!({ "levels": levels }))));
    vec![
        sample("clock", (320, 160), vec![]),
        sample("cpu-meter", (360, 222), (0..60).map(usage).collect()),
        sample("now-playing", (450, 222), playing),
        Sample { turned: true, ..sample("pomodoro", (200, 200), vec![]) },
        sample(
            "weather",
            (400, 222),
            vec![(
                "weather",
                json!({ "celsius": 17.6, "code": 2, "place": "Springfield", "days": [day("Mon", 19.0, 11.0), day("Tue", 22.4, 12.0), day("Wed", 16.0, 9.5), day("Thu", 8.0, -3.0)] }),
            )],
        ),
        sample(
            "world-clock",
            (310, 222),
            vec![("cities", json!({ "list": [{ "name": "Home", "offset": 0 }, { "name": "Tokyo", "offset": 32400 }, { "name": "Delhi", "offset": 19800 }, { "name": "Nowhere" }] }))],
        ),
    ]
}

fn carried(shape: &Carries, value: &Value) -> Carried {
    match shape {
        Carries::Optional(_) if value.is_null() => Carried::Absent,
        Carries::Optional(inner) => carried(inner, value),
        Carries::Number => Carried::Number(value.as_f64().unwrap()),
        Carries::Boolean => Carried::Boolean(value.as_bool().unwrap()),
        Carries::String => Carried::String(value.as_str().unwrap().to_owned()),
        Carries::List(item) => Carried::List(value.as_array().unwrap().iter().map(|value| carried(item, value)).collect()),
        Carries::Record(fields) => Carried::Record(fields.iter().map(|(name, shape)| carried(shape, &value[name])).collect()),
        Carries::Color | Carries::Vector => unimplemented!("no sample's messages have these"),
    }
}

fn cover() -> Vec<u8> {
    let picture = ::image::RgbaImage::from_fn(96, 96, |x, y| ::image::Rgba([(x * 2) as u8, (y * 2) as u8, if (x / 12 + y / 12) % 2 == 0 { 220 } else { 60 }, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, ::image::ImageFormat::Png).unwrap();
    png.into_inner()
}

/// Runs a sample's own script, and gives what it draws.
fn run(sample: &Sample) -> Vec<Shape> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/widgets").join(sample.name);
    let scratch = std::env::temp_dir().join(format!("glassdeck-capture-{}-{}", sample.name, std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let package = pack_folder(&folder, &scratch.join("widget.deck")).unwrap();
    let package = package.write_board(&scratch.join("widget.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
    let messages = read_messages(package.bridge_script().unwrap().as_deref()).unwrap();
    let (w, h) = sample.size;
    let widget = PlacedWidget { package: package.id().clone(), placement: Placement { x: 0, y: 0, w, h } };
    let mut instance = Instance::start(&widget, Installed { package: Rc::new(package), modified: SystemTime::UNIX_EPOCH }, None, glassdeck_luau::no_print());

    let mut live = LiveCache::default();
    if sample.name == "now-playing" {
        let name = LiveName::parse("cover").unwrap();
        live.put(name.clone(), cover()).unwrap();
        instance.live_changed(&[name]);
    }
    for (name, value) in &sample.messages {
        let (number, message) = messages.get(name).unwrap();
        instance.deliver_message(number, &encode(&message.shape, &carried(&message.shape, value)));
    }
    instance.tick(Instant::now(), Some(Duration::from_millis(16)));
    let drawn = instance.draw(built_in_font(), &live, Drawing::Gpu).map(|look| look.drawn);
    assert_eq!(instance.error(), None, "{}", sample.name);
    let Some(Drawn::Scene(shapes)) = drawn else { panic!("{} didn't draw a scene", sample.name) };
    drop(instance);
    std::fs::remove_dir_all(&scratch).unwrap();
    shapes
}

fn captures() -> Vec<(&'static str, Capture)> {
    let samples = samples().into_iter().map(|sample| {
        let area = (sample.size.0 + 2 * ORIGIN.0, sample.size.1 + 2 * ORIGIN.1);
        (sample.name, (area, (ORIGIN.0 as f32, ORIGIN.1 as f32), sample.turned, run(&sample)))
    });
    let groups = scenes().into_iter().filter(|scene| NAMES.contains(&scene.name));
    let groups = groups.map(|scene| (scene.name, (scene.area, (0.0, 0.0), scene.turned, scene.shapes)));
    let wide = picture(1, (COLOUR_ATLAS.0 + 76, 12), Area { x: 10.0, y: 20.0, w: 180.0, h: 60.0 }, 10.0, None);
    let small = picture(2, (24, 24), Area { x: 70.25, y: 30.25, w: 48.0, h: 72.0 }, 6.0, None);
    samples.chain(groups).chain([("wide", ((200, 120), (0.0, 0.0), false, vec![wide, small]))]).collect()
}

fn path(name: &str, extension: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/captures").join(format!("{name}.{extension}"))
}

fn read(name: &str) -> (Capture, Vec<u8>) {
    let shapes = std::fs::read(path(name, "msgpack")).unwrap();
    let shapes = rmpv::decode::read_value(&mut &shapes[..]).unwrap();
    (rmpv::ext::from_value(shapes).unwrap(), std::fs::read(path(name, "rgba")).unwrap())
}

fn drawn_by_the_painter((area, origin, turned, shapes): &Capture) -> Vec<u8> {
    let offscreen = Offscreen::new(*area).unwrap();
    let gl = &offscreen.gl;
    clear(gl, offscreen.framebuffer());
    let target = Target { framebuffer: Some(offscreen.framebuffer()), viewport: [0, 0, area.0 as i32, area.1 as i32], clip: None, area: *area, turned: *turned };
    ShapePainter::new(gl).unwrap().draw(gl, shapes, *origin, &target).unwrap();
    read_framebuffer(gl, offscreen.framebuffer(), *area)
}

fn read_stack() -> (Stack, Vec<u8>) {
    let stack = std::fs::read(path("stack", "msgpack")).unwrap();
    let stack = rmpv::decode::read_value(&mut &stack[..]).unwrap();
    (rmpv::ext::from_value(stack).unwrap(), std::fs::read(path("stack", "rgba")).unwrap())
}

/// A stack's captures, from the bottom one to the top, and where each goes
fn stacked((_, _, captures): &Stack) -> Vec<(Rect, Vec<Shape>)> {
    let place = |(name, (x, y)): &(String, (u32, u32))| {
        let (((w, h), (left, top), _, shapes), _) = read(name);
        (Rect { x: *x, y: *y, w: w - 2 * left as u32, h: h - 2 * top as u32 }, shapes)
    };
    captures.iter().map(place).collect()
}

fn stack_drawn_by_the_painter(stack: &Stack) -> Vec<u8> {
    let &(size, turned, _) = stack;
    let offscreen = Offscreen::new(size).unwrap();
    let gl = &offscreen.gl;
    clear(gl, offscreen.framebuffer());
    let mut painter = ShapePainter::new(gl).unwrap();
    for (at, shapes) in &stacked(stack) {
        let Rect { x, y, w, h } = if turned { at.turned(size) } else { *at };
        let clip = Some([x, y, w, h].map(|side| side as i32));
        let target = Target { framebuffer: Some(offscreen.framebuffer()), viewport: [0, 0, size.0 as i32, size.1 as i32], clip, area: size, turned };
        painter.draw(gl, shapes, (at.x as f32, at.y as f32), &target).unwrap();
    }
    read_framebuffer(gl, offscreen.framebuffer(), size)
}

/// Uses the captures as they're kept, so they don't have to be captured again.
#[test]
#[ignore = "writes testdata/captures/stack.*"]
fn write_the_stack() {
    let mut bytes = Vec::new();
    rmpv::encode::write_value(&mut bytes, &rmpv::ext::to_value(stack()).unwrap()).unwrap();
    std::fs::write(path("stack", "msgpack"), bytes).unwrap();
    std::fs::write(path("stack", "rgba"), stack_drawn_by_the_painter(&stack())).unwrap();
}

/// With pixels among them, and in part of a bigger framebuffer, as the receiver does
#[test]
fn the_gl_painter_redraws_what_changes_as_it_redraws_everything() {
    use super::screen::Screen;

    const SIZE: (u32, u32) = (700, 450);
    let ((w, h), _, _) = stack();
    let widgets = stacked(&stack());
    let at = Rect { x: 37, y: 21, w, h };
    let all = [Rect::of_size((w, h))];
    for turned in [false, true] {
        let offscreen = Offscreen::new(SIZE).unwrap();
        let gl = &offscreen.gl;
        let framebuffer = Some(offscreen.framebuffer());
        let mut painter = ShapePainter::new(gl).unwrap();
        let mut screen = Screen::new((w, h));
        for (layer, (at, shapes)) in (0..).zip(&widgets) {
            screen.put(layer, *at, Drawn::Scene(shapes.clone())).unwrap();
        }
        clear(gl, offscreen.framebuffer());
        let stale = screen.take_stale(0).unwrap();
        painter.redraw(gl, &screen.scenes(), &stale, framebuffer, at, turned).unwrap();

        for step in 0..12u32 {
            let (from, shapes) = &widgets[step as usize % widgets.len()];
            match step % 4 {
                0 => screen.remove(step % 6),
                1 => screen.put(3, Rect { x: 40 + step * 9, y: 50 + step * 5, w: 150, h: 90 }, Drawn::Pixels(vec![0x8040_0020 + step; 150 * 90])).unwrap(),
                _ => screen.put(step % 6, Rect { x: from.x / 2 + step, y: from.y / 2 + step, ..*from }, Drawn::Scene(shapes.clone())).unwrap(),
            }
            painter.forget(gl, &screen.take_unused());
            let stale = screen.take_stale(0).unwrap();
            painter.redraw(gl, &screen.scenes(), &stale, framebuffer, at, turned).unwrap();
            let part = read_framebuffer(gl, offscreen.framebuffer(), SIZE);

            clear(gl, offscreen.framebuffer());
            painter.redraw(gl, &screen.scenes(), &all, framebuffer, at, turned).unwrap();
            let full = read_framebuffer(gl, offscreen.framebuffer(), SIZE);
            let (wrong, furthest) = difference(&part, &full, 0);
            assert_eq!(wrong, 0, "step {step}, turned {turned}: out by {furthest}");
            let outside = |(i, pixel): (usize, &[u8; 4])| {
                let (x, y) = (i as u32 % SIZE.0, i as u32 / SIZE.0);
                at.intersection(Rect { x, y, w: 1, h: 1 }).is_none() && *pixel != [0; 4]
            };
            assert!(!full.as_chunks::<4>().0.iter().enumerate().any(outside), "step {step}: it drew outside its place");
        }
    }
}

#[test]
fn the_stack_is_up_to_date_and_overlaps() {
    let (kept, reference) = read_stack();
    assert_eq!(kept, stack());
    let (wrong, furthest) = difference(&stack_drawn_by_the_painter(&kept), &reference, 1);
    assert_eq!(wrong, 0, "the GL painter is out by {furthest}");
    let widgets = stacked(&kept);
    let covered = |(i, (at, _)): (usize, &(Rect, Vec<Shape>))| widgets[i + 1..].iter().any(|(above, _)| above.intersection(*at).is_some());
    assert_eq!(widgets.iter().enumerate().filter(|&widget| covered(widget)).count(), widgets.len() - 1);
}

#[test]
#[ignore = "writes testdata/captures, and the clocks' times change"]
fn write_the_captures() {
    let captures = captures();
    assert_eq!(captures.iter().map(|(name, _)| *name).collect::<Vec<_>>(), NAMES);
    for (name, capture) in captures {
        let mut bytes = Vec::new();
        rmpv::encode::write_value(&mut bytes, &rmpv::ext::to_value(&capture).unwrap()).unwrap();
        std::fs::write(path(name, "msgpack"), bytes).unwrap();
        std::fs::write(path(name, "rgba"), drawn_by_the_painter(&capture)).unwrap();
        assert_eq!(read(name).0, capture, "{name} doesn't read back as it was");
    }
}

/// One painter draws them all on the keyboard, and keeps each picture by its key.
#[test]
fn a_bitmaps_key_names_the_same_pixels_in_every_capture() {
    fn check(shapes: Vec<Shape>, seen: &mut HashMap<u64, Arc<Bitmap>>) {
        for shape in shapes {
            match shape {
                Shape::Group { shapes, .. } => check(shapes, seen),
                Shape::Bitmap { bitmap, .. } => {
                    let first = seen.entry(bitmap.key).or_insert_with(|| Arc::clone(&bitmap));
                    assert_eq!(*first, bitmap, "two bitmaps have key {}", bitmap.key);
                }
                _ => {}
            }
        }
    }
    let mut seen = HashMap::new();
    for name in NAMES {
        check(read(name).0.3, &mut seen);
    }
    assert!(!seen.is_empty());
}

#[test]
fn both_painters_draw_the_captures() {
    for name in NAMES {
        let (capture, reference) = read(name);
        let (area, origin, turned, shapes) = &capture;
        assert!(reference.iter().any(|&channel| channel != 0), "{name} is blank");

        let (wrong, furthest) = difference(&drawn_by_the_painter(&capture), &reference, 1);
        assert_eq!(wrong, 0, "{name}: the GL painter is out by {furthest}");

        let mut planner = Planner::default();
        let atlas = planner.atlas_size();
        let all = Rect::of_size(*area);
        let plan = planner.plan(&[Scene { shapes, origin: *origin, clip: all }], &[all], *area, *turned);
        let ours = drawn_by_the_slang_shader(&files(&plan, atlas, &reference));
        let (wrong, furthest) = difference(&ours, &reference, 1);
        println!("{name}: {} shapes, {} passes, {} images, at most {furthest} out", plan.shapes.len(), plan.passes.len(), plan.images.len());
        assert_eq!(wrong, 0, "{name}: the planned drawing is out by {furthest}");
    }
}
