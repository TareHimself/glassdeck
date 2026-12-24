//! Draws glassdeck-gpu's captured widgets with its painter for Murrine, and compares them with the GL
//! painter's pictures of them. Then it redraws only what changes in a stack of them that overlap, and
//! compares that with redrawing all of it. Last, it draws the stack as the display needs it: in part of
//! a bigger image, with its byte order.

use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::widgets::murrine::{self as widget_painter, MurrinePainter};
use glassdeck_gpu::widgets::murrine_display::MurrineDisplay;
use glassdeck_gpu::widgets::plan::Scene;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_gpu::widgets::screen::Screen;
use murrine::{Kbase, LinkedWork};
use murrine::framebuffer::ImageFormat;
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_widget::{Drawn, Shape};

use crate::checks::{self, UNTOUCHED};
use crate::imported::Buffer;
use crate::widgets::{Target, compare};

/// The second round should find every picture already uploaded.
const ROUNDS: u32 = 2;
/// The most that any widget scene but `paths` is allowed
const TOLERANCE: u8 = 5;

struct CaptureFile {
    name: &'static str,
    shapes: &'static [u8],
    reference: &'static [u8],
}

macro_rules! capture {
    ($name:literal) => {
        CaptureFile {
            name: $name,
            shapes: include_bytes!(concat!("../../glassdeck-gpu/testdata/captures/", $name, ".msgpack")),
            reference: include_bytes!(concat!("../../glassdeck-gpu/testdata/captures/", $name, ".rgba")),
        }
    };
}

const CAPTURES: [CaptureFile; 9] = [
    capture!("clock"),
    capture!("cpu-meter"),
    capture!("now-playing"),
    capture!("pomodoro"),
    capture!("weather"),
    capture!("world-clock"),
    capture!("groups"),
    capture!("turned"),
    capture!("wide"),
];

/// The size, whether it's turned, and captures from the bottom one to the top, each with where its top
/// left goes
type Stack = ((u32, u32), bool, Vec<(String, (u32, u32))>);

const STACK: &[u8] = include_bytes!("../../glassdeck-gpu/testdata/captures/stack.msgpack");
const STACK_REFERENCE: &[u8] = include_bytes!("../../glassdeck-gpu/testdata/captures/stack.rgba");

enum Change {
    /// A layer, a capture, and where its top left goes
    Put(u32, &'static str, (u32, u32)),
    Remove(u32),
}
use Change::{Put, Remove};

/// What changes in the stack, and then which buffer is drawn
const UPDATES: [(&[Change], usize); 14] = [
    (&[Put(3, "clock", (250, 40))], 0),
    (&[Put(3, "clock", (250, 40))], 1),
    // It's under four others.
    (&[Put(0, "weather", (10, 10))], 0),
    (&[Put(2, "cpu-meter", (30, 170)), Put(3, "clock", (250, 40))], 0),
    (&[Put(5, "pomodoro", (400, 190))], 0),
    // This buffer missed four updates.
    (&[], 1),
    (&[Remove(1)], 1),
    (&[Put(1, "world-clock", (200, 100)), Put(4, "groups", (101, 77))], 0),
    (&[Put(0, "now-playing", (190, 178)), Put(4, "groups", (100, 77))], 0),
    (&[Put(9, "weather", (33, 41))], 1),
    (&[Remove(9), Remove(0), Put(7, "groups", (320, 240))], 0),
    (&[Remove(2), Remove(3), Remove(5)], 1),
    (&[Remove(1), Remove(4), Remove(7)], 0),
    (&[], 1),
];

struct Capture {
    name: &'static str,
    area: [u32; 2],
    origin: (f32, f32),
    turned: bool,
    shapes: Vec<Shape>,
    reference: Vec<u32>,
}

impl Capture {
    fn read(file: &CaptureFile) -> Result<Self> {
        let value = rmpv::decode::read_value(&mut &file.shapes[..])?;
        let ((width, height), origin, turned, shapes): ((u32, u32), _, _, _) =
            rmpv::ext::from_value(value)?;
        let reference = picture(file.reference, [width, height])?;
        Ok(Self { name: file.name, area: [width, height], origin, turned, shapes, reference })
    }

    /// Its shapes, where its widget's top left goes to `at`
    fn at(&self, (x, y): (u32, u32)) -> (Rect, Vec<Shape>) {
        let [w, h] = self.area;
        let (left, top) = self.origin;
        (Rect { x, y, w: w - 2 * left as u32, h: h - 2 * top as u32 }, self.shapes.clone())
    }
}

fn picture(rgba: &[u8], [width, height]: [u32; 2]) -> Result<Vec<u32>> {
    let (pixels, rest) = rgba.as_chunks::<4>();
    ensure!(
        rest.is_empty() && pixels.len() == (width * height) as usize,
        "its picture isn't {width}x{height}"
    );
    Ok(pixels.iter().copied().map(u32::from_le_bytes).collect())
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let mut captures = Vec::new();
    for file in &CAPTURES {
        captures.push(Capture::read(file).with_context(|| format!("reading {}", file.name))?);
    }
    let mut painter = MurrinePainter::new(gpu)?;
    let mut failed = Vec::new();
    for round in 1..=ROUNDS {
        for capture in &captures {
            let passed = draw(gpu, &mut painter, capture)
                .with_context(|| format!("drawing {}, round {round}", capture.name))?;
            if !passed {
                failed.push(format!("{} (round {round})", capture.name));
            }
        }
    }
    let nothing = Capture {
        name: "nothing",
        area: [100, 50],
        origin: (0.0, 0.0),
        turned: false,
        shapes: Vec::new(),
        reference: vec![0; 100 * 50],
    };
    if !draw(gpu, &mut painter, &nothing).context("drawing nothing")? {
        failed.push(nothing.name.into());
    }
    ensure!(failed.is_empty(), "these are wrong: {}", failed.join(", "));
    println!("milestone 4, real widgets: PASS");
    redraw_changes(gpu, &mut painter, &captures)
}

fn redraw_changes(gpu: &Kbase, painter: &mut MurrinePainter, captures: &[Capture]) -> Result<()> {
    let capture = |name: &str| {
        captures.iter().find(|capture| capture.name == name).with_context(|| format!("there's no {name}"))
    };
    let (size, turned, widgets): Stack =
        rmpv::ext::from_value(rmpv::decode::read_value(&mut &STACK[..])?)?;
    let area = [size.0, size.1];
    let everything = [Rect::of_size(size)];
    let mut screen = Screen::new(size);
    for (layer, (name, at)) in (0..).zip(&widgets) {
        let (at, shapes) = capture(name)?.at(*at);
        screen.put(layer, at, Drawn::Scene(shapes))?;
    }

    // These start out as garbage, like the display's.
    let buffers = [Target::new(gpu, area)?, Target::new(gpu, area)?];
    for (index, buffer) in buffers.iter().enumerate() {
        let stale = screen.take_stale(index)?;
        ensure!(stale == everything, "a new buffer should lack everything, not {stale:?}");
        submit(gpu, painter, &screen.scenes(), &stale, turned, &all_of(buffer))?;
        let found = compare(buffer, area, &picture(STACK_REFERENCE, area)?, TOLERANCE);
        println!("a stack of {} widgets, buffer {index}: {found}", widgets.len());
        ensure!(found.passed(), "buffer {index} is wrong");
    }
    println!("milestone 4, overlapping widgets: PASS");

    let mut redrawn = 0;
    for (step, (changes, index)) in UPDATES.iter().enumerate() {
        for change in *changes {
            match *change {
                Put(layer, name, at) => {
                    let (at, shapes) = capture(name)?.at(at);
                    screen.put(layer, at, Drawn::Scene(shapes))?;
                }
                Remove(layer) => screen.remove(layer),
            }
        }
        let stale = screen.take_stale(*index)?;
        let pixels: u64 = stale.iter().map(|part| part.pixels()).sum();
        let part = submit(gpu, painter, &screen.scenes(), &stale, turned, &all_of(&buffers[*index]))?;

        let full = Target::new(gpu, area)?;
        let all = submit(gpu, painter, &screen.scenes(), &everything, turned, &all_of(&full))?;
        let found = compare(&buffers[*index], area, &full.pixels(), 0);
        println!(
            "update {step}, buffer {index}: {} parts, {}% of the pixels, {part}; all of it: {all}; {found}",
            stale.len(),
            pixels * 100 / everything[0].pixels()
        );
        ensure!(found.passed(), "update {step} isn't the same as redrawing everything");
        redrawn += pixels;
    }
    let share = redrawn * 100 / (everything[0].pixels() * UPDATES.len() as u64);
    ensure!(share < 100, "it redrew {share}% of the pixels");
    println!("milestone 4, redrawing only what changes: PASS");
    draw_for_the_display(gpu, painter, captures)
}

/// Draws the stack off-screen, but as it would go into a display buffer.
fn draw_for_the_display(
    gpu: &Kbase,
    painter: &mut MurrinePainter,
    captures: &[Capture],
) -> Result<()> {
    // Not on a tile, or at an address an image could start at
    const AT: (u32, u32) = (37, 21);
    const SIZE: [u32; 2] = [711, 453];
    // Part of several tiles
    const PART: Rect = Rect { x: 211, y: 93, w: 157, h: 101 };
    const SPOILT: u32 = 0x1234_5678;

    let (size, turned, widgets): Stack =
        rmpv::ext::from_value(rmpv::decode::read_value(&mut &STACK[..])?)?;
    let mut screen = Screen::new(size);
    for (layer, (name, at)) in (0..).zip(&widgets) {
        let capture = captures.iter().find(|capture| capture.name == name);
        let (at, shapes) = capture.with_context(|| format!("there's no {name}"))?.at(*at);
        screen.put(layer, at, Drawn::Scene(shapes))?;
    }
    let scenes = screen.scenes();
    let at = Rect { x: AT.0, y: AT.1, w: size.0, h: size.1 };
    let reference = picture(STACK_REFERENCE, [size.0, size.1])?;
    let expected = |x: u32, y: u32| {
        let inside = (at.x..at.x + at.w).contains(&x) && (at.y..at.y + at.h).contains(&y);
        inside.then(|| {
            let [r, g, b, a] = reference[((y - at.y) * at.w + x - at.x) as usize].to_le_bytes();
            u32::from_le_bytes([b, g, r, a])
        })
    };

    let mut buffer = Target::with_format(gpu, ImageFormat::Bgra8, SIZE)?;
    let target = widget_painter::Target { image: buffer.image, at };
    let timing = submit(gpu, painter, &scenes, &[Rect::of_size(size)], turned, &target)?;
    check_placed(&buffer, SIZE, expected, &format!("all of it, {timing}"))?;

    // Spoiling more than is redrawn shows that only that part is.
    let drawn = buffer.pixels();
    let redrawn = if turned { PART.turned(size) } else { PART };
    let redrawn = Rect { x: at.x + redrawn.x, y: at.y + redrawn.y, ..redrawn };
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            buffer.write(x, y, SPOILT);
        }
    }
    let timing = submit(gpu, painter, &scenes, &[PART], turned, &target)?;
    let (mut wrong, mut redrawn_pixels) = (0, 0);
    for (i, got) in (0..).zip(buffer.pixels()) {
        let (x, y) = (i % SIZE[0], i / SIZE[0]);
        let inside = redrawn.intersection(Rect { x, y, w: 1, h: 1 }).is_some();
        redrawn_pixels += u32::from(inside);
        let want = if inside { drawn[i as usize] } else { SPOILT };
        wrong += u32::from(got != want);
    }
    println!("as the display needs it, part of it: {timing}; {redrawn_pixels} pixels, {wrong} wrong");
    ensure!(u64::from(redrawn_pixels) == PART.pixels(), "the part isn't all inside the image");
    ensure!(wrong == 0, "{wrong} pixels are wrong after redrawing part of it");
    ensure!(buffer.around_is(UNTOUCHED), "memory round the image changed");
    println!("milestone 4, drawing as the display needs it: PASS");
    Ok(())
}

/// Draws the stack with the code the receiver would use, but into two dma-bufs of our own, like the
/// display's. Half the redraws are checked once their fence has signalled, as the receiver's are, and
/// each of the others is only checked by the one after it. The stack changes meanwhile. It's all
/// undone, so both buffers have to end up as the GL painter's picture.
pub fn draw_as_the_receiver(heap: &OwnedFd) -> Result<()> {
    const SIZE: (u32, u32) = (1920, 1080);
    const STRIDE: u32 = SIZE.0 * 4;
    const AT: (u32, u32) = (37, 21);
    const UPDATES: u32 = 60;
    /// DRM's ARGB8888, as `AR24`
    const ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
    const LINEAR: u64 = 0;

    let captures = CAPTURES.iter().map(Capture::read).collect::<Result<Vec<_>>>()?;
    let (size, turned, widgets): Stack =
        rmpv::ext::from_value(rmpv::decode::read_value(&mut &STACK[..])?)?;
    let stack = PlacedCaptures { captures, widgets };
    let mut screen = Screen::new(size);
    for layer in 0..stack.layers() {
        let (at, look) = stack.placed(layer)?;
        screen.put(layer, at, look)?;
    }

    let len = (STRIDE * SIZE.1) as usize;
    let mut buffers = [Buffer::new(heap, len)?, Buffer::new(heap, len)?];
    for buffer in &mut buffers {
        buffer.with_words(|words| words.fill(UNTOUCHED))?;
    }
    let layout = BufferLayout {
        width: SIZE.0,
        height: SIZE.1,
        fourcc: ARGB8888,
        stride: STRIDE,
        offset: 0,
        modifier: LINEAR,
    };
    let at = Rect { x: AT.0, y: AT.1, w: size.0, h: size.1 };
    let handles = || buffers.each_ref().map(|buffer| (buffer.fd.as_fd(), layout));
    let wrong = BufferLayout { fourcc: ARGB8888 + 1, ..layout };
    ensure!(MurrineDisplay::open(handles().map(|(fd, _)| (fd, wrong)), at).is_err(), "it took the wrong format");
    let outside = Rect { x: SIZE.0 - 1, ..at };
    ensure!(MurrineDisplay::open(handles(), outside).is_err(), "it took a picture outside its buffers");
    let mut display = MurrineDisplay::open(handles(), at)?;

    let started = Instant::now();
    let mut last = None;
    let mut waits = Duration::ZERO;
    for update in 0..UPDATES {
        stack.update(&mut screen, update)?;
        let index = update as usize % buffers.len();
        let stale = screen.take_stale(index)?;
        let unused = screen.take_unused();
        let before = Instant::now();
        let (next, fence) = display.redraw(index, &screen.scenes(), &stale, &unused, turned)?;
        waits += before.elapsed();
        display = next;
        if update / 4 % 2 == 0 {
            checks::or_exit(fence.wait(checks::EVENT_WAIT));
            display = checks::or_exit(display.finish());
        }
        last = Some(fence);
    }
    println!("{UPDATES} redraws took {:?}, {waits:?} of it waiting or recording", started.elapsed());

    // Only what each still lacks: redrawing it all would hide what the updates got wrong.
    for index in 0..buffers.len() {
        let stale = screen.take_stale(index)?;
        if !stale.is_empty() {
            let unused = screen.take_unused();
            let (next, fence) = display.redraw(index, &screen.scenes(), &stale, &unused, turned)?;
            display = next;
            last = Some(fence);
        }
    }
    // Every redraw but the last has been checked.
    checks::or_exit(last.context("nothing was drawn")?.wait(checks::EVENT_WAIT));
    let signalled = Instant::now();
    let display = checks::or_exit(display.finish());
    println!("checking the last redraw took {:?} once its fence had signalled", signalled.elapsed());
    checks::or_exit(display.finish().context("finishing again, with nothing to check"));

    let reference = picture(STACK_REFERENCE, [size.0, size.1])?;
    for (index, buffer) in buffers.iter_mut().enumerate() {
        check_receivers(index, buffer, SIZE.0, at, &reference)?;
    }
    println!("milestone 4, drawing as the receiver does: PASS");
    Ok(())
}

/// The captures of a stack, and where each of its layers goes.
struct PlacedCaptures {
    captures: Vec<Capture>,
    widgets: Vec<(String, (u32, u32))>,
}

impl PlacedCaptures {
    fn layers(&self) -> u32 {
        self.widgets.len() as u32
    }

    fn placed(&self, layer: u32) -> Result<(Rect, Drawn)> {
        let (name, at) = self.widgets.get(layer as usize).context("there's no such layer")?;
        let capture = self.captures.iter().find(|capture| capture.name == name);
        let (at, shapes) = capture.with_context(|| format!("there's no {name}"))?.at(*at);
        Ok((at, Drawn::Scene(shapes)))
    }

    /// Even updates remove, cover or move a layer, and the odd one after puts it back.
    fn update(&self, screen: &mut Screen, update: u32) -> Result<()> {
        let layer = update / 2 % self.layers();
        match (update % 2, update / 2 % 3) {
            (0, 0) => {
                screen.remove(layer);
                Ok(())
            }
            (0, 1) => {
                let pixel = 0x8040_2060 + update;
                screen.put(layer, Rect { x: 50, y: 40, w: 200, h: 150 }, Drawn::Pixels(vec![pixel; 200 * 150]))
            }
            (0, _) => {
                let (at, look) = self.placed((layer + 1) % self.layers())?;
                screen.put(layer, Rect { x: at.x / 2, y: at.y / 2, ..at }, look)
            }
            _ => {
                let (at, look) = self.placed(layer)?;
                screen.put(layer, at, look)
            }
        }
    }
}

/// `buffer`, whose rows are `width` pixels, should hold `reference` in `at`, and nothing round it.
fn check_receivers(index: usize, buffer: &mut Buffer, width: u32, at: Rect, reference: &[u32]) -> Result<()> {
    let (largest, outside) = buffer.with_words(|words| {
        let (mut largest, mut outside) = (0, 0);
        for (i, &got) in (0..).zip(words.iter()) {
            let (x, y): (u32, u32) = (i % width, i / width);
            if at.intersection(Rect { x, y, w: 1, h: 1 }).is_none() {
                outside += u32::from(got != UNTOUCHED);
                continue;
            }
            let want = reference[((y - at.y) * at.w + x - at.x) as usize].to_le_bytes();
            let [b, g, r, a] = got.to_le_bytes();
            let channels = [r, g, b, a].into_iter().zip(want);
            largest = channels.map(|(got, want)| got.abs_diff(want)).fold(largest, u8::max);
        }
        (largest, outside)
    })?;
    println!(
        "as the receiver draws, buffer {index}: largest difference {largest} \
         (allowed {TOLERANCE}), {outside} changed outside"
    );
    ensure!(largest <= TOLERANCE && outside == 0, "buffer {index} is wrong");
    Ok(())
}

/// `expected` gives a pixel's colour in the picture, and nothing outside it.
fn check_placed(
    buffer: &Target,
    [width, _]: [u32; 2],
    expected: impl Fn(u32, u32) -> Option<u32>,
    what: &str,
) -> Result<()> {
    let (mut largest, mut outside) = (0, 0);
    for (i, got) in (0..).zip(buffer.pixels()) {
        match expected(i % width, i / width) {
            Some(want) => {
                let channels = got.to_le_bytes().into_iter().zip(want.to_le_bytes());
                largest = channels.map(|(got, want)| got.abs_diff(want)).fold(largest, u8::max);
            }
            None => outside += u32::from(got != UNTOUCHED),
        }
    }
    println!(
        "as the display needs it, {what}: largest difference {largest} (allowed {TOLERANCE}), \
         {outside} changed outside"
    );
    ensure!(largest <= TOLERANCE, "a channel is out by {largest}");
    ensure!(outside == 0, "{outside} pixels outside the picture changed");
    ensure!(buffer.around_is(UNTOUCHED), "memory round the image changed");
    Ok(())
}

struct Timing {
    jobs: usize,
    recorded: Duration,
    finished: Duration,
}

impl std::fmt::Display for Timing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Self { jobs, recorded, finished } = self;
        write!(f, "{jobs} jobs, recorded in {recorded:?}, fence after {finished:?}")
    }
}

fn all_of(target: &Target) -> widget_painter::Target {
    let image = target.image;
    widget_painter::Target { image, at: Rect::of_size((image.width(), image.height())) }
}

/// Redraws `parts` of the picture in `target`, and waits for every job. Its caller keeps its memory.
fn submit(
    gpu: &Kbase,
    painter: &mut MurrinePainter,
    scenes: &[Scene],
    parts: &[Rect],
    turned: bool,
    target: &widget_painter::Target,
) -> Result<Timing> {
    let started = Instant::now();
    // SAFETY: the last call took every event of its jobs, or exited. `target` and `painter` are kept
    // and left alone until this one has too.
    let jobs = unsafe { painter.record(scenes, parts, turned, target) }?;
    let recorded = started.elapsed();
    if jobs.is_empty() {
        return Ok(Timing { jobs: 0, recorded, finished: recorded });
    }
    let count = jobs.len();
    let mut work = LinkedWork::default();
    work.extend(jobs)?;
    // SAFETY: as above, and any error before every event below exits.
    let (fence, running) = checks::or_exit(unsafe { gpu.submit_linked(&work) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    let finished = started.elapsed();
    checks::finish(running)?;
    Ok(Timing { jobs: count, recorded, finished })
}

fn draw(gpu: &Kbase, painter: &mut MurrinePainter, capture: &Capture) -> Result<bool> {
    let Capture { name, area, origin, turned, shapes, reference } = capture;
    let target = Target::new(gpu, *area)?;
    let clip = Rect::of_size((area[0], area[1]));
    let scene = Scene { shapes, origin: *origin, clip };
    let timing = submit(gpu, painter, &[scene], &[clip], *turned, &all_of(&target))?;
    let found = compare(&target, *area, reference, TOLERANCE);
    println!("{name}: {timing}, {found}: {}", if found.passed() { "PASS" } else { "FAIL" });
    Ok(found.passed())
}
