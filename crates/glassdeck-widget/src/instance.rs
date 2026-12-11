//! One placed widget: its own Luau VM running `keyboard.luau`, or the error that stopped it.
//! The script registers its callbacks on the injected `widget` table and keeps its state in its own locals.

use glassdeck_luau::events::{Event, deliver_options, install_events};
use glassdeck_luau::keyboard::{install_keyboard_globals, keyboard_script};
use glassdeck_luau::messages::{ScriptMessages, Sending, Sent, read_messages};
use glassdeck_messages::Half;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use fontdue::Font;
use glassdeck_luau::placement::{Placement, PlacedWidget};
use glassdeck_luau::{LiveName, LuaResultExt, PackageResources, Print, ResourceRef, Vm, decode, encode, is_crash};
use glassdeck_package::{Board, ResourceKind};
use mlua::{Function, Table, Value};

use crate::Installed;
use crate::draw::{self, Align, Area, Color, Command, Measure, Measurer, ResourceCache, SceneCache, Shape};
use crate::text::{Fit, Overflow, Scrolls};
use crate::live::LiveCache;
use crate::ui::Ui;
use crate::vectors::vector;

const ERROR_FILL: &str = "#4a0d0de0";
const ERROR_STROKE: &str = "#ff6b6b";
const ERROR_TEXT_SIZE: f32 = 12.0;
/// Scrolling text redraws the tile at most this often, since it's rasterised on the CPU.
const SCROLL_FRAME: Duration = Duration::from_millis(33);
/** How often a widget that keeps drawing logs what its draws cost */
const DRAW_REPORT_EVERY: Duration = Duration::from_secs(10);

/// What a widget's draws cost since its last report.
#[derive(Default)]
struct DrawTimes {
    draws: u32,
    luau: Duration,
    raster: Duration,
    worst: Duration,
    since: Option<Instant>,
}

impl DrawTimes {
    /// Counts a draw, and gives the line to log once `DRAW_REPORT_EVERY` has passed, starting over.
    fn record(&mut self, label: &str, drawing: Drawing, luau: Duration, raster: Duration, now: Instant) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        self.draws += 1;
        self.luau += luau;
        self.raster += raster;
        self.worst = self.worst.max(luau + raster);
        let window = now.saturating_duration_since(since);
        if window < DRAW_REPORT_EVERY {
            return None;
        }
        let n = f64::from(self.draws);
        let line = format!(
            "{label}: {:.1} draws/s, {:.2} ms Luau + {:.2} ms {} each, worst {:.2} ms, {:.1}% of a core",
            n / window.as_secs_f64(),
            ms(self.luau) / n,
            ms(self.raster) / n,
            drawing.doing(),
            ms(self.worst),
            100.0 * (self.luau + self.raster).as_secs_f64() / window.as_secs_f64()
        );
        *self = Self { since: Some(now), ..Self::default() };
        Some(line)
    }
}

pub struct Instance {
    pub label: String,
    pub package: String,
    pub placement: Placement,
    pub installed: Installed,
    run: Run,
}

/// Turns a panic into an error, so one widget's doesn't stop the rest. After one, the widget's script
/// must never run again. It can't catch a full stack or running out of memory.
pub(crate) fn contained<T>(act: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(act)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
        Err(anyhow!("Glassdeck crashed running this script: {}", text.unwrap_or("it didn't say why")))
    })
}

enum Run {
    Running(Box<Running>),
    Failed(Failed),
}

/// A widget whose script runs, and what its draws keep between them.
struct Running {
    live: Live,
    images: ResourceCache,
    scene_cache: SceneCache,
    /// What the last `on_draw` drew, redrawn without running it while text scrolls.
    drawn: Vec<Command>,
    scrolls: Scrolls,
    scrolling: bool,
    last_scroll_frame: Option<Instant>,
    /// `drawn` has to be painted again, without running the script: it moved, or a resource it uses changed.
    repaint: bool,
    measured: bool,
    times: DrawTimes,
}

struct Failed {
    error: String,
    /// The package is broken, rather than a call took too long.
    crashed: bool,
    /// The error tile still has to be drawn.
    unshown: bool,
}

impl Failed {
    fn new(error: String, crashed: bool) -> Self {
        Self { error, crashed, unshown: true }
    }
}

/// The `script.on_` events a widget has.
struct Events {
    draw: Event,
    resize: Event,
    unload: Event,
    options: Event,
}

impl Events {
    fn new() -> Self {
        Self { draw: Event::new("draw"), resize: Event::new("resize"), unload: Event::new("unload"), options: Event::new("options") }
    }
}

/// Field order matters: the Lua values drop before the VM that owns them.
struct Live {
    events: Events,
    messages: ScriptMessages,
    ui: Ui,
    vm: Vm,
}

/// Who turns a widget's drawing into pixels: this process's CPU, or a GPU that takes scenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawing {
    Cpu,
    Gpu,
}

impl Drawing {
    fn doing(self) -> &'static str {
        match self {
            Self::Cpu => "rasterising",
            Self::Gpu => "making the scene",
        }
    }
}

/// A widget's new look: premultiplied ARGB pixels, or a scene for the GPU, in the widget's own pixels.
pub enum Drawn {
    Pixels(Vec<u32>),
    Scene(Vec<Shape>),
}

impl Instance {
    /// Never fails: a module that can't start shows its error in its own rectangle. `print` takes what
    /// the script prints, instead of the process's own output.
    pub fn start(index: usize, widget: &PlacedWidget, installed: Installed, saved: Option<Vec<u8>>, print: Option<Print>) -> Self {
        let label = format!("widget {index} ({})", widget.package);
        let run = match contained(|| Live::start(&installed.package, widget, saved, print)) {
            Ok(live) => Run::Running(Box::new(Running::new(live))),
            Err(e) => failed(&label, e),
        };
        Self::with(run, label, widget, installed)
    }

    /// One that isn't run, because its package is blocked. It shows why in its own rectangle.
    pub fn blocked(index: usize, widget: &PlacedWidget, installed: Installed, error: &str) -> Self {
        let label = format!("widget {index} ({})", widget.package);
        println!("{label}: not run, because it crashed before: {error}");
        Self::with(Run::Failed(Failed::new(error.to_owned(), true)), label, widget, installed)
    }

    fn with(run: Run, label: String, widget: &PlacedWidget, installed: Installed) -> Self {
        Self { label, package: widget.package.to_string(), placement: widget.placement, installed, run }
    }

    /// Stops it, because its package is blocked now. It shows why, like one that crashed itself.
    pub fn block(&mut self, error: &str) {
        self.run = Run::Failed(Failed::new(error.to_owned(), true));
    }

    /// The options from the implicit host (a blank `host.luau`), to `script.on_options`.
    pub fn deliver_options(&mut self, payload: &[u8]) {
        self.with_live(|live| deliver_options(&live.vm, &live.events.options, payload).map(drop));
    }

    /// What the script sent its host half since the last call.
    pub fn take_messages(&mut self) -> Vec<Sent> {
        match &self.run {
            Run::Running(running) => running.live.messages.take_sent(),
            Run::Failed(_) => Vec::new(),
        }
    }

    /// A message from the host half, to its `bridge.on_<message>` callback.
    pub fn deliver_message(&mut self, message: u16, payload: &[u8]) {
        self.with_live(|live| live.messages.deliver(&live.vm, message, payload));
    }

    /// Live resources the widget host stored or dropped for this instance; it's painted again with them.
    pub fn live_changed(&mut self, names: &[LiveName]) {
        let Run::Running(running) = &mut self.run else { return };
        for name in names {
            running.images.forget(&ResourceRef::Live(name.clone()));
            running.scene_cache.forget(&ResourceRef::Live(name.clone()));
        }
        running.repaint = true;
    }

    pub fn resize(&mut self, placement: Placement) {
        self.placement = placement;
        match &mut self.run {
            Run::Running(running) => running.images = ResourceCache::new(),
            Run::Failed(failed) => failed.unshown = true,
        }
        self.with_live(|live| {
            live.ui.resize(placement.w, placement.h);
            live.ui.request_redraw();
            match live.events.resize.callback() {
                Some(on_resize) => live.vm.call::<()>(&on_resize, vector((placement.w as f32, placement.h as f32))).context("in script.on_resize"),
                None => Ok(()),
            }
        });
    }

    /// Paints what it last drew again, without running its script, such as after something covered it.
    pub fn repaint(&mut self) {
        match &mut self.run {
            Run::Running(running) => running.repaint = true,
            Run::Failed(failed) => failed.unshown = true,
        }
    }

    pub fn move_to(&mut self, placement: Placement) {
        self.placement = placement;
        self.repaint();
    }

    /// What `unload` handed back, encoded for the next VM's `init`.
    pub fn unload(self) -> Option<Vec<u8>> {
        let Run::Running(running) = self.run else { return None };
        let live = running.live;
        let result = contained(|| -> Result<Option<Vec<u8>>> {
            let Some(on_unload) = live.events.unload.callback() else { return Ok(None) };
            let saved: Value = live.vm.call(&on_unload, ()).context("in script.on_unload")?;
            if saved.is_nil() { Ok(None) } else { encode(saved).map(Some) }
        });
        result.unwrap_or_else(|e| {
            eprintln!("error: {}: unload: {e:#}", self.label);
            None
        })
    }

    pub fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) {
        self.with_live(|live| {
            live.ui.redraw_if_due(now);
            live.vm.run_due_timers(now)?;
            if let Some(dt) = frame_dt {
                for frame in live.ui.take_frames() {
                    live.vm.call::<()>(&frame, dt.as_secs_f64())?;
                    live.ui.request_redraw();
                }
            }
            Ok(())
        });
    }

    pub fn next_timer(&self) -> Option<Instant> {
        match &self.run {
            Run::Running(running) => [running.live.vm.next_timer(), running.live.ui.redraw_at()].into_iter().flatten().min(),
            Run::Failed(_) => None,
        }
    }

    /// The error that stopped the script, if one did.
    pub fn error(&self) -> Option<&str> {
        match &self.run {
            Run::Failed(failed) => Some(&failed.error),
            Run::Running(_) => None,
        }
    }

    /// The error, if the package is broken. It isn't one for a call that took too long.
    pub fn crash(&self) -> Option<&str> {
        match &self.run {
            Run::Failed(Failed { error, crashed: true, .. }) => Some(error),
            Run::Failed(Failed { crashed: false, .. }) | Run::Running(_) => None,
        }
    }

    pub fn wants_frame(&self) -> bool {
        matches!(&self.run, Run::Running(running) if running.live.ui.wants_frame() || running.scrolling)
    }

    /// The instance's new look, if anything asked for a redraw. An error always comes as pixels.
    pub fn draw(&mut self, font: &Font, resources: &LiveCache, drawing: Drawing) -> Option<Drawn> {
        let size = (self.placement.w, self.placement.h);
        if let Run::Running(running) = &mut self.run {
            match running.draw(&self.label, &self.installed.package, size, font, resources, drawing) {
                Ok(drawn) => return drawn,
                Err(e) => self.run = failed(&self.label, e),
            }
        }
        match &mut self.run {
            Run::Failed(failed) if failed.unshown => {
                failed.unshown = false;
                Some(error_tile(&self.package, &failed.error, size, font))
            }
            _ => None,
        }
    }

    fn with_live(&mut self, act: impl FnOnce(&mut Live) -> Result<()>) {
        if let Run::Running(running) = &mut self.run
            && let Err(e) = contained(|| act(&mut running.live))
        {
            self.run = failed(&self.label, e);
        }
    }
}

impl Running {
    fn new(live: Live) -> Self {
        Self {
            live,
            images: ResourceCache::new(),
            scene_cache: SceneCache::default(),
            drawn: Vec::new(),
            scrolls: Scrolls::default(),
            scrolling: false,
            last_scroll_frame: None,
            repaint: false,
            measured: false,
            times: DrawTimes::default(),
        }
    }

    /// Its new look, if anything asked for a redraw.
    fn draw(&mut self, label: &str, package: &Rc<Board>, size: (u32, u32), font: &Font, resources: &LiveCache, drawing: Drawing) -> Result<Option<Drawn>> {
        let now = Instant::now();
        let pan_due = self.scrolling && self.last_scroll_frame.is_none_or(|at| now.saturating_duration_since(at) >= SCROLL_FRAME);
        let rerun = self.live.ui.take_redraw();
        let repaint = std::mem::take(&mut self.repaint);
        if !(rerun || pan_due || repaint) {
            return Ok(None);
        }
        let started = Instant::now();
        let read = |resource: &ResourceRef| match resource {
            ResourceRef::Packaged(packaged) => package.resource(packaged).map(Some),
            ResourceRef::Live(name) => Ok(resources.get(name)),
        };
        let (drawn, listed) = contained(|| {
            if rerun {
                self.drawn = self.live.draw(&mut Measurer { font, images: &mut self.images, read: &read })?;
            }
            let listed = started.elapsed();
            let drawn = match drawing {
                Drawing::Cpu => Drawn::Pixels(draw::to_argb(&draw::render(&self.drawn, size, font, &mut self.images, &read, &mut self.scrolls, now)?)),
                Drawing::Gpu => Drawn::Scene(draw::scene(&self.drawn, font, &mut self.images, &mut self.scene_cache, &read, &mut self.scrolls, now)?),
            };
            self.scrolling = self.scrolls.finish_render();
            self.last_scroll_frame = Some(now);
            Ok((drawn, listed))
        })?;
        let total = started.elapsed();
        if let Some(line) = self.times.record(label, drawing, listed, total - listed, Instant::now()) {
            println!("{line}");
        }
        if !self.measured {
            self.measured = true;
            let memory_kb = self.live.vm.used_memory() / 1024;
            println!("{label}: first draw {:.2} ms in Luau + {:.2} ms {}, VM {memory_kb} KB", ms(listed), ms(total - listed), drawing.doing());
        }
        Ok(Some(drawn))
    }
}

impl Live {
    fn start(package: &Rc<Board>, widget: &PlacedWidget, saved: Option<Vec<u8>>, print: Option<Print>) -> Result<Self> {
        let source = package.keyboard_script()?.with_context(|| format!("{} has no keyboard.luau", package.id()))?;
        let vm = Vm::new()?;
        if let Some(print) = print {
            vm.install_print(print)?;
        }
        let ui = Ui::new(widget.placement.w, widget.placement.h);
        vm.install_live_resources()?;
        install_keyboard_globals(&vm)?;
        vm.seal()?;
        vm.lua().globals().set("path", crate::path::path_api(vm.lua())?).lua_context("installing path")?;
        vm.lua().globals().set("sprite", crate::sprite::sprite_api(vm.lua(), PackageResources::of(package))?).lua_context("installing sprite")?;
        let saved = saved.map(|bytes| decode(vm.lua(), &bytes)).transpose()?.unwrap_or(Value::Nil);
        let events = Events::new();
        let api = widget_api(&vm, &ui, &events, saved)?;
        vm.install_resources(&api, ResourceKind::Keyboard, &[], &PackageResources::of(package))?;
        vm.lua().globals().set("script", api).lua_context("injecting script")?;
        let messages = ScriptMessages::install(vm.lua(), read_messages(package.bridge_script()?.as_deref())?, Half::Keyboard, Sending::Messages { limit: None })?;
        vm.load::<()>(&source, "keyboard.luau")?;
        if events.draw.callback().is_none() {
            bail!("keyboard.luau must register a draw function with script.on_draw");
        }
        Ok(Self { events, messages, ui, vm })
    }

    fn draw(&self, measure: &mut dyn Measure) -> Result<Vec<Command>> {
        let on_draw = self.events.draw.callback().context("script.on_draw was never called")?;
        self.ui.begin_draw();
        let commands = self.vm.call::<()>(&on_draw, self.ui.clone()).context("in script.on_draw").and_then(|()| {
            self.ui.finish_draw(measure, &|draw, size| self.vm.call::<()>(draw, size))
        });
        self.ui.end_draw();
        commands
    }
}

/// The `script` table `keyboard.luau` sees: its events, `saved`, and the redraw triggers.
fn widget_api(vm: &Vm, ui: &Ui, events: &Events, saved: Value) -> Result<Table> {
    let lua = vm.lua();
    let api = keyboard_script(vm)?;
    install_events(lua, &api, &[&events.draw, &events.resize, &events.unload, &events.options])?;
    let redrawn = ui.clone();
    let redraw = lua
        .create_function(move |_, ()| {
            redrawn.request_redraw();
            Ok(())
        })
        .lua_context("creating script.redraw")?;
    api.raw_set("redraw", redraw).lua_context("creating script.redraw")?;
    let framed = ui.clone();
    let request_frame = lua
        .create_function(move |_, callback: Function| {
            framed.request_frame(callback);
            Ok(())
        })
        .lua_context("creating script.request_frame")?;
    api.raw_set("request_frame", request_frame).lua_context("creating script.request_frame")?;
    api.raw_set("saved", saved).lua_context("creating script.saved")?;
    Ok(api)
}

fn failed(label: &str, error: anyhow::Error) -> Run {
    eprintln!("error: {label}: {error:#}");
    Run::Failed(Failed::new(format!("{error:#}"), is_crash(&error)))
}

fn error_tile(module: &str, message: &str, (w, h): (u32, u32), font: &Font) -> Drawn {
    let color = |hex: &str| Color::parse(hex).expect("error tile colors are valid");
    let (w, h) = (w as f32, h as f32);
    let mut commands = vec![
        Command::Rect {
            area: Area { x: 1.0, y: 1.0, w: w - 2.0, h: h - 2.0 },
            fill: Some(color(ERROR_FILL).into()),
            stroke: Some((color(ERROR_STROKE), 2.0)),
            radius: 8.0,
            shadow: None,
        },
        Command::Text {
            text: module.to_owned(),
            x: 8.0,
            y: 6.0,
            size: 14.0,
            color: Color::WHITE,
            align: Align::Left,
            fit: Some(Fit { width: w - 16.0, overflow: Overflow::Ellipsis }),
            font: None,
        },
    ];
    commands.push(Command::Text {
        text: message.to_owned(),
        x: 8.0,
        y: 26.0,
        size: ERROR_TEXT_SIZE,
        color: color(ERROR_STROKE),
        align: Align::Left,
        fit: Some(Fit { width: w - 16.0, overflow: Overflow::Wrap { lines: None, line_height: 1.25, height: Some(h - 32.0) } }),
        font: None,
    });
    let no_assets = |resource: &ResourceRef| -> Result<Option<Vec<u8>>> { anyhow::bail!("the error tile has no {resource}") };
    let tile = draw::render(&commands, (w as u32, h as u32), font, &mut ResourceCache::new(), &no_assets, &mut Scrolls::default(), Instant::now())
        .expect("the error tile draws");
    Drawn::Pixels(draw::to_argb(&tile))
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use glassdeck_package::pack_folder;

    use super::*;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn module(name: &str, script: &str) -> (Scratch, Installed) {
        module_with(name, script, &[])
    }

    /// A packed module whose folder also has `files`, as (path under assets/, contents).
    fn module_with(name: &str, script: &str, files: &[(&str, &[u8])]) -> (Scratch, Installed) {
        module_in(name, script, None, files)
    }

    fn module_in(name: &str, script: &str, bridge: Option<&str>, files: &[(&str, &[u8])]) -> (Scratch, Installed) {
        module_with_pictures(name, script, bridge, files, glassdeck_package::BoardPictures::AsTheyAre)
    }

    fn module_with_pictures(name: &str, script: &str, bridge: Option<&str>, files: &[(&str, &[u8])], pictures: glassdeck_package::BoardPictures) -> (Scratch, Installed) {
        let dir = std::env::temp_dir().join(format!("glassdeck-widget-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        if let Some(bridge) = bridge {
            fs::write(dir.join("src/bridge.luau"), bridge).unwrap();
        }
        for (path, contents) in files {
            let path = dir.join("src/assets").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        fs::write(
            dir.join("src/manifest.json"),
            r#"{ "format": 1, "api": "0.3.0", "id": "local.user.test", "title": "Test", "version": "1.0.0", "type": "widget", "details": { "format": 1, "size": { "w": 64, "h": 32 } } }"#,
        )
        .unwrap();
        fs::write(dir.join("src/keyboard.luau"), script).unwrap();
        let package = pack_folder(&dir.join("src"), &dir.join("widget.deck")).unwrap();
        let package = package.write_board(&dir.join("widget.board"), |_| unreachable!("it's a widget"), pictures).unwrap();
        let modified = fs::metadata(package.path().unwrap()).unwrap().modified().unwrap();
        (Scratch(dir), Installed { package: Rc::new(package), modified })
    }

    /// Blank ASTC blocks of the right size, squeezed as a board's are
    struct BlankAstc;

    impl glassdeck_package::PictureEncoder for BlankAstc {
        fn encode(&self, _: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
            let blocks = vec![0; (width.div_ceil(4) * height.div_ceil(4) * 16) as usize];
            let file = glassdeck_astc::AstcImage::new(glassdeck_astc::Block::FOUR, width, height, blocks)?.to_file();
            Ok(zstd::bulk::compress(&file, 3)?)
        }
    }

    #[test]
    fn a_boards_pictures_are_astc_and_its_sprites_cells_are_in_slots() {
        let script = r#"
            local cells = sprite.manual(script.resources.cells)
            assert(cells.frames == 8)
            script.on_draw(function(ui)
                ui:image(script.resources.logo, { size = 8 })
                ui:sprite(cells, { frame = 6, offset = vector.create(8, 0), size = 16, filter = "pixel" })
            end)
        "#;
        let json = br#"{ "cell": { "w": 8, "h": 8 }, "delay": 100 }"#;
        let files: [(&str, &[u8]); 3] = [("keyboard/cells.sprite.json", json), ("keyboard/cells.sprite.1.png", &cell_sheet(4, 2)), ("keyboard/logo.png", &cell_sheet(1, 1))];
        let (_scratch, installed) = module_with_pictures("astc-board", script, None, &files, glassdeck_package::BoardPictures::ForTheKeyboard(&BlankAstc));
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let drawn = instance.draw(&font(), &LiveCache::default(), Drawing::Gpu).expect("the first draw");
        assert_eq!(instance.error(), None);
        let Drawn::Scene(shapes) = drawn else { panic!("drawn for the GPU, so a scene") };
        let [Shape::Bitmap { bitmap: logo, part: None, filter: crate::Filter::Linear, .. }, Shape::Bitmap { bitmap: cells, part: Some(part), filter: crate::Filter::Pixel, .. }] = shapes.as_slice() else {
            panic!("a linear and a pixel bitmap, not {shapes:?}")
        };
        assert!(matches!(logo.pixels, crate::Pixels::Astc4x4(_)) && (logo.width, logo.height) == (8, 8));
        assert!(matches!(cells.pixels, crate::Pixels::Astc4x4(_)));
        assert_eq!((cells.width, cells.height), (96, 12), "8 slots of 12x12 for 8x8 cells, in one row as they fit");
        assert_eq!(*part, crate::BitmapPart { x: 5 * 12 + 1, y: 1, w: 8, h: 8 }, "frame 6 is the sixth slot");

        let (_scratch, installed) = module_with_pictures("astc-cpu", script, None, &files, glassdeck_package::BoardPictures::ForTheKeyboard(&BlankAstc));
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("an error tile");
        assert!(instance.error().is_some_and(|e| e.contains("only the GPU draws")), "{:?}", instance.error());
    }

    fn widget() -> PlacedWidget {
        PlacedWidget { package: glassdeck_package::QualifiedId::parse("widget.local.user.test").unwrap(), placement: Placement { x: 0, y: 0, w: 64, h: 32 } }
    }

    fn font() -> Font {
        crate::load_font(None).unwrap()
    }

    fn pixels(drawn: &Drawn) -> &[u32] {
        match drawn {
            Drawn::Pixels(pixels) => pixels,
            Drawn::Scene(_) => panic!("drawn on the CPU, so pixels"),
        }
    }

    fn opaque_pixels(tile: &Drawn) -> usize {
        pixels(tile).iter().filter(|p| *p >> 24 == 0xFF).count()
    }

    #[test]
    fn draws_once_then_only_when_asked() {
        let script = r##"
            local n = 3
            script.on_options(function(options)
                if options.n ~= n then
                    n = options.n
                    script.redraw()
                end
            end)
            script.on_draw(function(ui) ui:rect({ size = vector.create(ui.size.x / 2, ui.size.y), fill = color.hex("#ff0000") }) end)
        "##;
        let (_scratch, installed) = module("draws", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let first = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        assert_eq!(opaque_pixels(&first), 32 * 32);
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_none());

        instance.deliver_options(&rmpv_map_n(3));
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_none(), "options alone don't redraw");
        instance.deliver_options(&rmpv_map_n(5));
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_some());
    }

    #[test]
    fn a_message_only_redraws_when_the_script_asks() {
        let bridge = "export type size = KeyboardState<{ n: number }>\n";
        let script = r##"
            local n = 1
            bridge.on_size(function(size)
                if size.n ~= n then
                    n = size.n
                    script.redraw()
                end
            end)
            script.on_draw(function(ui) ui:rect({ size = vector.create(n, 1), fill = color.hex("#ffffff") }) end)
        "##;
        let (_scratch, installed) = module_in("messages", script, Some(bridge), &[]);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let host = Vm::new().unwrap();
        let sent = ScriptMessages::install(host.lua(), read_messages(Some(bridge)).unwrap(), Half::Host, Sending::Messages { limit: None }).unwrap();
        let send = |instance: &mut Instance, n: u8| {
            host.load::<()>(&format!("keyboard.bridge.size({{ n = {n} }})"), "host.luau").unwrap();
            for message in sent.take_sent() {
                instance.deliver_message(message.message, &message.payload);
            }
        };
        send(&mut instance, 1);
        assert_eq!(opaque_pixels(&instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw")), 1);
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_none(), "a message alone doesn't redraw");

        send(&mut instance, 5);
        assert_eq!(opaque_pixels(&instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("asked for")), 5);
        assert!(matches!(instance.run, Run::Running(_)));
    }

    #[test]
    fn a_move_paints_again_without_running_the_script() {
        let script = r##"
            local draws = 0
            script.on_draw(function(ui)
                draws += 1
                ui:rect({ size = vector.create(draws, 1), fill = color.hex("#ffffff") })
            end)
        "##;
        let (_scratch, installed) = module("moves", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        assert_eq!(opaque_pixels(&instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw")), 1);
        instance.move_to(Placement { x: 10, ..widget().placement });
        assert_eq!(opaque_pixels(&instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("painted again")), 1);
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_none());
        instance.repaint();
        assert_eq!(opaque_pixels(&instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("painted again")), 1);

        instance.resize(Placement { w: 48, ..widget().placement });
        assert_eq!(opaque_pixels(&instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("drawn at its new size")), 2);
    }

    #[test]
    fn saved_state_survives_a_reload_and_misuse_fails_loudly() {
        let script = r##"
            local count = (script.saved or 0) + 1
            script.on_unload(function() return count end)
            script.on_draw(function(ui) ui:rect({ size = vector.create(count, 1), fill = color.hex("#ffffff") }) end)
        "##;
        let (_scratch, installed) = module("saved", script);
        let first = Instance::start(0, &widget(), installed.clone(), None, None);
        let saved = first.unload();
        let mut second = Instance::start(0, &widget(), installed, saved, None);
        let tile = second.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        assert_eq!(opaque_pixels(&tile), 2, "count was 1, then 2 after the reload");

        let (_scratch, installed) = module("no-draw", "script.on_resize(function() end)");
        let instance = Instance::start(0, &widget(), installed, None, None);
        assert!(matches!(instance.run, Run::Failed(Failed { error: ref m, .. }) if m.contains("script.on_draw")));

        let twice = "script.on_draw(function() end)\nscript.on_draw(function() end)";
        let (_scratch, installed) = module("twice", twice);
        let instance = Instance::start(0, &widget(), installed, None, None);
        assert!(matches!(instance.run, Run::Failed(Failed { error: ref m, .. }) if m.contains("already called")));
        assert_eq!(instance.crash(), instance.error());

        let timers = "script.on_draw(function() end)\nscript.every(1, function() script.redraw() end)";
        let (_scratch, installed) = module("timer", timers);
        let instance = Instance::start(0, &widget(), installed, None, None);
        assert!(matches!(instance.run, Run::Running(_)));
        assert!(instance.next_timer().is_some());
    }

    #[test]
    fn draws_an_image_from_a_keyboard_resource() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#00ff00"/></svg>"##;
        let script = r##"
            local dot = script.resources.icons.dot
            script.on_draw(function(ui) ui:image(dot, { size = 16 }) end)
        "##;
        let (_scratch, installed) = module_with("image", script, &[("keyboard/icons/dot.svg", svg.as_bytes())]);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let tile = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        assert!(matches!(instance.run, Run::Running(_)));
        assert_eq!(opaque_pixels(&tile), 16 * 16);
    }

    /// Each cell of the test sheets is a solid colour of its own.
    fn cell_colour(index: u32) -> [u8; 3] {
        [40 + 25 * index, 200 - 20 * index, 90 + 13 * index].map(|c| c as u8)
    }

    fn cell_argb(index: u32) -> u32 {
        let [r, g, b] = cell_colour(index);
        0xFF00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    }

    /// A PNG `columns` by `rows` cells of 8x8 pixels.
    fn cell_sheet(columns: u32, rows: u32) -> Vec<u8> {
        let mut sheet = resvg::tiny_skia::Pixmap::new(columns * 8, rows * 8).unwrap();
        let width = sheet.width();
        for (at, pixel) in sheet.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (at as u32 % width, at as u32 / width);
            let [r, g, b] = cell_colour(y / 8 * columns + x / 8);
            pixel.copy_from_slice(&[r, g, b, 255]);
        }
        sheet.encode_png().unwrap()
    }

    fn sprite_instance(name: &str, script: &str) -> (Scratch, Instance) {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
        let json = br#"{ "cell": { "w": 8, "h": 8 }, "delay": 100, "delays": { "2": 300 } }"#;
        let files: [(&str, &[u8]); 3] = [
            ("keyboard/cells.sprite.json", json),
            ("keyboard/cells.sprite.1.png", &cell_sheet(4, 2)),
            ("keyboard/dot.svg", svg.as_bytes()),
        ];
        let (scratch, installed) = module_with(name, script, &files);
        (scratch, Instance::start(0, &widget(), installed, None, None))
    }

    #[test]
    fn a_sprite_draws_only_its_cell_scaled_up() {
        let script = r#"
            local cells = sprite.manual(script.resources.cells)
            assert(cells.frames == 8 and cells.duration == 1.0 and cells:delay(2) == 0.3)
            script.on_draw(function(ui)
                ui:sprite(cells, { frame = 3, size = 24 })
                -- 10 wraps around 8 frames to the second
                ui:sprite(cells, { frame = 10, offset = vector.create(32, 0), size = 24 })
            end)
        "#;
        let (_scratch, mut instance) = sprite_instance("sprite-cpu", script);
        let tile = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        assert_eq!(instance.error(), None);
        let pixels = pixels(&tile);
        for (left, index) in [(0, 2), (32, 1)] {
            for y in 0..24 {
                for x in left..left + 24 {
                    assert_eq!(pixels[y * 64 + x], cell_argb(index), "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_filter_is_one_of_three() {
        let script = r#"script.on_draw(function(ui) ui:sprite(sprite.manual(script.resources.cells), { frame = 1, filter = "smooth" }) end)"#;
        let (_scratch, mut instance) = sprite_instance("sprite-filter", script);
        drop(instance.draw(&font(), &LiveCache::default(), Drawing::Gpu));
        assert!(instance.error().is_some_and(|e| e.contains(r#"filter is "linear", "nearest" or "pixel""#)), "{:?}", instance.error());
    }

    #[test]
    fn a_sprites_cell_is_padded_with_its_own_edge_for_the_gpu() {
        let script = r#"
            local cells = sprite.auto(script.resources.cells)
            assert(cells.frames == 8 and cells:frame(0.45) == 3)
            script.on_draw(function(ui) ui:sprite(cells, { time = 0.85, size = 24 }) end)
        "#;
        let (_scratch, mut instance) = sprite_instance("sprite-gpu", script);
        let drawn = instance.draw(&font(), &LiveCache::default(), Drawing::Gpu).expect("the first draw");
        assert_eq!(instance.error(), None);
        let Drawn::Scene(shapes) = drawn else { panic!("drawn for the GPU, so a scene") };
        let [Shape::Bitmap { bitmap, part: Some(part), .. }] = shapes.as_slice() else { panic!("one cell of a bitmap, not {} shapes", shapes.len()) };
        // Cell 7 is in the third column of the second row, and each cell has a pixel of padding all round.
        assert_eq!(*part, crate::BitmapPart { x: 21, y: 11, w: 8, h: 8 });
        assert_eq!((bitmap.width, bitmap.height), (40, 20));
        let [r, g, b] = cell_colour(6);
        for y in part.y - 1..part.y + part.h + 1 {
            for x in part.x - 1..part.x + part.w + 1 {
                let at = ((y * bitmap.width + x) * 4) as usize;
                let crate::Pixels::Rgba(rgba) = &bitmap.pixels else { panic!("a deck's sprite is RGBA") };
                assert_eq!(rgba[at..at + 4], [r, g, b, 255], "({x}, {y})");
            }
        }
    }

    #[test]
    fn a_sprite_in_a_row_is_its_cells_size() {
        let script = r#"
            local cells = sprite.manual(script.resources.cells)
            script.on_draw(function(ui) ui:row({ align = "start" }, function() ui:sprite(cells, { frame = 2 }) end) end)
        "#;
        let (_scratch, mut instance) = sprite_instance("sprite-row", script);
        let tile = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        assert_eq!(instance.error(), None);
        let opaque: Vec<u32> = pixels(&tile).iter().copied().filter(|p| *p >> 24 == 0xFF).collect();
        assert_eq!(opaque.len(), 8 * 8);
        assert!(opaque.iter().all(|p| *p == cell_argb(1)));
    }

    #[test]
    fn a_sprite_that_cant_be_cut_or_drawn_is_an_error() {
        let at_start = [
            (r#"sprite.auto(live.resource("cover"))"#, "live resource"),
            ("sprite.auto(script.resources.dot)", "isn't a .sprite.json"),
        ];
        let when_drawn = [
            ("ui:sprite(script.resources.cells)", "expected a sprite from sprite.auto or sprite.manual"),
            ("ui:sprite(manual, { frame = 0/0 })", "isn't a number it can use"),
            ("ui:sprite(manual, { time = 2 })", "time"),
            ("ui:sprite(auto, { frame = 2 })", "frame"),
            ("ui:sprite(auto, {})", "needs time = seconds"),
            ("ui:sprite(auto, { time = 1/0 })", "isn't a number it can use"),
        ];
        let made = "local auto = sprite.auto(script.resources.cells)
local manual = sprite.manual(script.resources.cells)";
        let scripts = at_start
            .iter()
            .map(|(call, error)| (format!("local s = {call}
script.on_draw(function(ui) end)"), *error))
            .chain(when_drawn.iter().map(|(call, error)| (format!("{made}
script.on_draw(function(ui) {call} end)"), *error)));
        for (n, (script, error)) in scripts.enumerate() {
            let (_scratch, mut instance) = sprite_instance(&format!("sprite-refused-{n}"), &script);
            instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("an error tile");
            let said = instance.error().unwrap_or("no error");
            assert!(said.contains(error), "{script}\nsaid: {said}");
        }
    }

    #[test]
    fn a_playing_sprite_asks_for_a_redraw_when_its_frame_ends() {
        let script = r#"
            local cells = sprite.auto(script.resources.cells)
            script.on_draw(function(ui) ui:sprite(cells, { time = 0.15, size = 8 }) end)
        "#;
        let (_scratch, mut instance) = sprite_instance("sprite-redraw", script);
        let before = Instant::now();
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        let drawn = Instant::now();
        assert_eq!(instance.error(), None);
        let due = instance.next_timer().expect("a redraw when frame 2 ends");
        let left = Duration::from_millis(250);
        assert!(before + left <= due && due <= drawn + left, "{:?} after the draw started", due - before);
        instance.tick(due - Duration::from_millis(1), None);
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_none(), "not due yet");
        instance.tick(due, None);
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_some(), "due");
    }

    #[test]
    fn draws_text_in_a_font_the_module_bundles() {
        let script = r##"
            local noto = script.resources.fonts.noto
            script.on_draw(function(ui) ui:text("漢A", { font_size = 24, font = noto }) end)
        "##;
        let noto = include_bytes!("../fonts/NotoSansJP-Bold.otf");
        let (_scratch, installed) = module_with("font", script, &[("keyboard/fonts/noto.otf", noto)]);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let tile = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("the first draw");
        assert!(matches!(instance.run, Run::Running(_)));
        assert!(opaque_pixels(&tile) > 0);
    }

    #[test]
    fn a_font_that_isnt_one_becomes_an_error_tile() {
        let script = r##"
            local bad = script.resources.fonts.bad
            script.on_draw(function(ui) ui:text("A", { font = bad }) end)
        "##;
        let (_scratch, installed) = module_with("bad-font", script, &[("keyboard/fonts/bad.ttf", b"not a font")]);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("an error tile");
        assert!(
            matches!(instance.run, Run::Failed(Failed { error: ref m, .. }) if m.contains("as a font")),
            "{:?}",
            match &instance.run {
                Run::Failed(Failed { error: m, .. }) => m.as_str(),
                Run::Running(_) => "running",
            }
        );
    }

    #[test]
    fn draws_a_live_resource_once_it_arrives() {
        let script = r##"
            local cover = live.resource("cover")
            local draws = 0
            script.on_draw(function(ui)
                draws += 1
                if draws == 1 then
                    ui:image(cover, { size = 16 })
                end
            end)
        "##;
        let (_scratch, installed) = module("live", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let mut live = LiveCache::default();
        assert_eq!(opaque_pixels(&instance.draw(&font(), &live, Drawing::Cpu).expect("the first draw")), 0);

        let cover = LiveName::parse("cover").unwrap();
        let mut green = resvg::tiny_skia::Pixmap::new(4, 4).unwrap();
        green.fill(resvg::tiny_skia::Color::from_rgba8(0, 255, 0, 255));
        live.put(cover.clone(), green.encode_png().unwrap()).unwrap();
        instance.live_changed(std::slice::from_ref(&cover));
        let tile = instance.draw(&font(), &live, Drawing::Cpu).expect("painted again with the new resource, without running the script");
        assert!(matches!(instance.run, Run::Running(_)));
        assert_eq!(opaque_pixels(&tile), 16 * 16);

        live.put(cover.clone(), Vec::new()).unwrap();
        instance.live_changed(&[cover]);
        assert_eq!(opaque_pixels(&instance.draw(&font(), &live, Drawing::Cpu).expect("a redraw after removal")), 0);
    }

    #[test]
    fn an_endless_draw_becomes_an_error_tile() {
        let script = "script.on_draw(function() while true do end end)";
        let (_scratch, installed) = module("endless", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let tile = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("an error tile");
        assert!(pixels(&tile).iter().any(|p| *p != 0));
        assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_none());
        assert!(matches!(instance.run, Run::Failed(Failed { error: ref m, .. }) if m.contains("used more than 100 ms of CPU time")));
        assert_eq!(instance.crash(), None, "it may only mean the machine was busy");
    }

    /// The error a script stops with, as drawn by the CPU and for the GPU.
    fn errors(name: &str, script: &str) -> [String; 2] {
        [Drawing::Cpu, Drawing::Gpu].map(|drawing| {
            let (_scratch, installed) = module(&format!("{name}-{drawing:?}"), script);
            let mut instance = Instance::start(0, &widget(), installed, None, None);
            assert!(instance.draw(&font(), &LiveCache::default(), drawing).is_some(), "{name} draws its error or itself");
            instance.error().unwrap_or("none").to_owned()
        })
    }

    #[test]
    fn a_script_cant_use_up_the_stack_or_the_memory() {
        let boxes = "script.on_draw(function(ui) local function d() ui:row(nil, function() ui:box(nil, d) end) end d() end)";
        assert!(errors("boxes", boxes).iter().all(|e| e.contains("boxes can only be 8 deep")));
        // As deep as both limits allow together.
        let deepest = "script.on_draw(function(ui)
            local function nest(rows, boxes)
                ui:row(nil, function()
                    if rows > 1 then nest(rows - 1, boxes) elseif boxes > 0 then ui:box(nil, function() nest(32, boxes - 1) end) end
                end)
            end
            nest(32, 8)
        end)";
        assert_eq!(errors("deepest", deepest), ["none", "none"]);
        let rows = "script.on_draw(function(ui) local function d() ui:row(nil, d) end d() end)";
        assert!(errors("rows", rows).iter().all(|e| e.contains("can only be 32 deep")));
        let table = "local t = {} script.on_draw(function() for i = 1, 1e9 do t[i] = string.rep('x', 1e6) .. i end end)";
        for error in errors("table", table) {
            assert!(error.contains("memory"), "{error}");
        }
        let text = "script.on_draw(function(ui) ui:text('0', { font_size = 200000 }) end)";
        assert!(errors("text", text).iter().all(|e| e.contains("200000 is more than 512")));
        let least = "script.on_draw(function(ui) ui:text('00000', { size = 1, overflow = 'shrink', min_font_size = 200000 }) end)";
        assert!(errors("least", least).iter().all(|e| e.contains("200000 is more than 512")));
        let fill = "script.on_draw(function(ui) ui:row({ size = 1e6 }, function() ui:text('0', { font_size = 'fill' }) end) end)";
        assert_eq!(errors("fill", fill), ["none", "none"]);
        let line = "script.on_draw(function(ui) ui:text(string.rep('M', 1000), { font_size = 512 }) end)";
        assert!(errors("line", line)[1].contains("is too big to draw"));
    }

    #[test]
    fn values_that_arent_numbers_or_colours_are_errors() {
        for (name, draw) in [
            ("accent", "ui:rect({ size = 4, fill = '#1\u{e9}234' })"),
            ("nan-width", "ui:text('scrolls along', { size = vector.create(0/0, 10), overflow = 'scroll' })"),
            ("infinite", "ui:text('x', { offset = vector.create(math.huge, 0) })"),
            ("nan-rect", "ui:rect({ size = vector.create(0/0, 4) })"),
            ("nan-share", "ui:row({}, function() ui:row({ w = 'NaN%' }, function() end) end)"),
        ] {
            for error in errors(name, &format!("script.on_draw(function(ui) {draw} end)")) {
                assert!(error != "none" && !error.contains("crashed"), "{name}: {error}");
            }
        }
        let negative = "script.on_draw(function(ui) ui:rect({ size = vector.create(-1, 10), fill = color.hex('#ffffff'), shadow = {} }) end)";
        assert_eq!(errors("negative", negative), ["none", "none"]);
    }

    #[test]
    fn shapes_that_would_need_endless_curves_are_errors() {
        let cubic = "path.new():move(vector.zero):cubic(vector.create(1e30, 0), vector.create(0, 1e30), vector.create(9, 9))";
        for (name, shape) in [
            ("arc-radius", "path.new():arc(vector.zero, 1e300, 0, 90)"),
            ("arc-angle", "path.new():arc(vector.zero, 10, 0, 1e12)"),
            ("arc-nan", "path.new():arc(vector.zero, 0/0, 0, 90)"),
            ("circle", "path.circle(vector.zero, 1e300)"),
            ("round-rect", "path.rect(vector.zero, 1e30, 1e299)"),
            ("cubic", cubic),
            ("polygon", "path.polygon({ vector.zero, vector.create(1e30, 0), vector.create(5, 5) })"),
            ("svg-arc", "path.svg('M0 0A1e300 1e300 0 0 1 5 5')"),
            ("svg-steps", "path.svg('m0 0' .. string.rep('l900000 0', 2))"),
        ] {
            for error in errors(name, &format!("script.on_draw(function(ui) ui:path({shape}, {{ fill = color.hex('#ffffff') }}) end)")) {
                assert!(error.contains("1000000"), "{name}: {error}");
            }
        }
        let curve = "path.new():move(vector.zero):cubic(vector.create(1, 0), vector.create(0, 1), vector.create(9, 9))";
        for (name, options) in [("scaled", "size = 1e30, viewbox = { size = 10 }, fill = color.hex('#ffffff')"), ("stroke", "stroke = color.hex('#ffffff'), stroke_width = 1e30")] {
            for error in errors(name, &format!("script.on_draw(function(ui) ui:path({curve}, {{ {options} }}) end)")) {
                assert!(error.contains("1000000"), "{name}: {error}");
            }
        }
        for (name, angle) in [("ui-arc-infinite", "math.huge"), ("ui-arc-nan", "0/0")] {
            assert!(errors(name, &format!("script.on_draw(function(ui) ui:arc(vector.create(10, 10), 5, 0, {angle}) end)")).iter().all(|e| e.contains("ui:arc")), "{name}");
        }
        let turns = "script.on_draw(function(ui) ui:arc(vector.create(10, 10), 5, 0, 1e12) ui:path(path.new():arc(vector.zero, 10, 0, 1e6), { fill = color.hex('#ffffff') }) end)";
        assert_eq!(errors("turns", turns), ["none", "none"]);
    }

    #[test]
    fn paths_count_towards_their_scripts_memory() {
        let (font, live) = (font(), LiveCache::default());
        for (name, each_draw, body) in [
            ("grows", 50, "path.new():move(vector.zero)\n local function add() p:line(vector.one) p:arc(vector.zero, 1e6, 0, 720) end"),
            ("many", 50, "{}\n local function add() p[#p + 1] = path.circle(vector.zero, 1e6) end"),
            ("svgs", 1, "{}\n local data = 'M0 0' .. string.rep('a9 9 0 0 1 9 9', 4000)\n local function add() p[#p + 1] = path.svg(data) end"),
        ] {
            let script = format!("local p = {body}\nscript.on_draw(function(ui) for i = 1, {each_draw} do add() end script.redraw() end)");
            let (_scratch, installed) = module(&format!("memory-{name}"), &script);
            let mut instance = Instance::start(0, &widget(), installed, None, None);
            for _ in 0..20_000 {
                instance.draw(&font, &live, Drawing::Gpu);
                if instance.error().is_some() {
                    break;
                }
            }
            assert!(instance.error().is_some_and(|e| e.contains("memory")), "{name}: {:?}", instance.error());
        }
    }

    #[test]
    fn a_widget_can_make_new_paths_for_every_draw() {
        let script = "script.on_draw(function(ui)
            for i = 1, 20 do
                local p = path.new():move(vector.zero)
                for j = 1, 100 do p:line(vector.create(j, i)) end
                ui:path(p:close(), { fill = color.hex('#ffffff') })
            end
            script.redraw()
        end)";
        let (_scratch, installed) = module("new-paths", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        let (font, live) = (font(), LiveCache::default());
        for _ in 0..1_000 {
            instance.draw(&font, &live, Drawing::Gpu);
            assert_eq!(instance.error(), None);
        }
    }

    #[test]
    fn one_draw_can_only_record_so_much() {
        let path = "local p = path.new():move(vector.zero) for i = 1, 1000 do p:line(vector.create(i, i)) end";
        let values = "local values = table.create(1000, 1)";
        // A few big paths use most of what a draw may record, so the calls after them reach the limit within
        // hundreds of calls, long before a slow machine reaches the CPU time limit.
        let most = "for i = 1, 15 do ui:path(p, { fill = color.hex('#ffffff') }) end";
        assert_eq!(errors("most", &format!("{path} script.on_draw(function(ui) {most} end)")), ["none", "none"]);
        for (name, method, before, call) in [
            ("rects", "rect", "", "ui:rect({ size = 1 })"),
            ("text", "text", "local text = string.rep('x', 10000)", "ui:text(text)"),
            ("graphs", "graph", values, "ui:graph(values, {})"),
            ("paths", "path", "", "ui:path(p, { fill = color.hex('#ffffff') })"),
            ("rows", "row", "", "ui:row({}, function() end)"),
            ("leaves", "path", "", "ui:row({}, function() ui:path(p, { fill = color.hex('#ffffff') }) end)"),
            ("boxes", "box", "", "ui:row({}, function() ui:box({}, function() ui:path(p, { fill = color.hex('#ffffff') }) end) end)"),
        ] {
            let script = format!("{path} {before} script.on_draw(function(ui) {most} for i = 1, 20000 do {call} end end)");
            for error in errors(name, &script) {
                assert!(error.contains(&format!("ui:{method}: that's too much to draw at once")), "{name}: {error}");
            }
        }
    }

    #[test]
    fn one_draw_can_only_make_so_many_pixels() {
        let script = "script.on_draw(function(ui) for i = 1, 60 do ui:text(i .. string.rep('M', 30), { font_size = 512 }) end end)";
        let (_scratch, installed) = module("pixels", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Gpu);
        assert!(instance.error().unwrap().contains("too many pixels"), "{:?}", instance.error());
    }

    #[test]
    fn a_png_too_big_to_draw_is_never_decoded() {
        let mut png = resvg::tiny_skia::Pixmap::new(1, 1).unwrap().encode_png().unwrap();
        png[16..24].copy_from_slice(&[0, 0, 0x4e, 0x20, 0, 0, 0x4e, 0x20]);
        let crc = png_crc(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        let script = "script.on_draw(function(ui) ui:image(script.resources.big, { size = 16 }) end)";
        for drawing in [Drawing::Cpu, Drawing::Gpu] {
            let (_scratch, installed) = module_with(&format!("big-{drawing:?}"), script, &[("keyboard/big.png", &png)]);
            let mut instance = Instance::start(0, &widget(), installed, None, None);
            assert!(instance.draw(&font(), &LiveCache::default(), drawing).is_some());
            assert!(instance.error().unwrap().contains("20000x20000 is too big to draw"), "{:?}", instance.error());
        }
    }

    fn png_crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(u32::MAX, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |crc, _| (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())))
    }

    #[test]
    fn a_panic_stops_only_its_own_widget() {
        assert!(contained(|| -> Result<()> { panic!("as {}", "text") }).unwrap_err().to_string().contains("as text"));
        assert!(contained(|| -> Result<()> { panic!("plain") }).unwrap_err().to_string().contains("plain"));
        let (_scratch, installed) = module("panics", "script.on_draw(function() end)");
        let mut broken = Instance::start(0, &widget(), installed, None, None);
        broken.with_live(|_| panic!("inside the widget"));
        assert!(broken.error().unwrap().contains("inside the widget"));
        assert!(broken.draw(&font(), &LiveCache::default(), Drawing::Gpu).is_some(), "its error tile");
        broken.tick(Instant::now(), None);
        assert_eq!(broken.unload(), None);
    }

    /// Set GLASSDECK_WIDGET_SHOTS to a folder to get a PNG of each.
    #[test]
    fn the_bundled_widgets_lay_out_at_any_size() {
        let widgets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/widgets");
        for name in ["clock", "weather"] {
            let dir = std::env::temp_dir().join(format!("glassdeck-widget-bundled-{name}-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            let _scratch = Scratch(dir.clone());
            let package = pack_folder(&widgets.join(name), &dir.join("widget.deck")).unwrap();
            let package = Rc::new(package.write_board(&dir.join("widget.board"), |_| unreachable!("it's a widget"), glassdeck_package::BoardPictures::AsTheyAre).unwrap());
            let modified = fs::metadata(package.path().unwrap()).unwrap().modified().unwrap();
            for (w, h) in [(120, 60), (240, 100), (480, 120)] {
                let installed = Installed { package: Rc::clone(&package), modified };
                let placed = PlacedWidget { placement: Placement { x: 0, y: 0, w, h }, ..widget() };
                let mut instance = Instance::start(0, &placed, installed, None, None);
                let tile = instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).expect("a first draw");
                assert!(instance.error().is_none(), "{name} at {w}x{h}: {:?}", instance.error());
                assert!(pixels(&tile).iter().any(|p| *p >> 24 != 0), "{name} at {w}x{h} drew nothing");
                if let Some(shots) = std::env::var_os("GLASSDECK_WIDGET_SHOTS") {
                    save_png(&tile, (w, h), &PathBuf::from(shots).join(format!("{name}-{w}x{h}.png")));
                }
            }
        }
    }

    fn save_png(tile: &Drawn, (w, h): (u32, u32), path: &std::path::Path) {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
        for (out, argb) in pixmap.pixels_mut().iter_mut().zip(pixels(tile)) {
            let [b, g, r, _] = argb.to_le_bytes();
            *out = resvg::tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
        }
        pixmap.save_png(path).unwrap();
    }

    #[test]
    fn drawing_outside_on_draw_is_an_error() {
        let script = r#"
            local kept
            script.on_draw(function(ui) kept = ui end)
            script.on_options(function() kept:text("hi") end)
        "#;
        let (_scratch, installed) = module("outside", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu);
        instance.deliver_options(&rmpv_map_n(1));
        assert!(matches!(instance.run, Run::Failed(Failed { error: ref m, .. }) if m.contains("only works inside script.on_draw")));
    }

    #[test]
    fn unknown_options_are_refused() {
        let script = "script.on_draw(function(ui) ui:text('hi', { colour = '#fff' }) end)";
        let (_scratch, installed) = module("typo", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu);
        assert!(matches!(instance.run, Run::Failed(Failed { error: ref m, .. }) if m.contains("unknown option colour")));
    }

    #[test]
    fn frame_requests_redraw_until_they_stop() {
        let script = r#"
            local frames = 0
            local function step(dt)
                frames += 1
                if frames < 2 then script.request_frame(step) end
            end
            script.request_frame(step)
            script.on_draw(function(ui) end)
        "#;
        let (_scratch, installed) = module("frames", script);
        let mut instance = Instance::start(0, &widget(), installed, None, None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu);
        let now = Instant::now();
        for expected in [true, true, false] {
            assert_eq!(instance.wants_frame(), expected);
            instance.tick(now, Some(Duration::from_millis(16)));
            assert_eq!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_some(), expected);
        }
    }

    #[test]
    fn scrolling_text_keeps_asking_for_frames_and_short_text_does_not() {
        for (title, scrolls) in [("a title far too long for a sixty four pixel tile", true), ("hi", false)] {
            let script = format!("script.on_draw(function(ui) ui:text({title:?}, {{ size = vector.create(64, 20), overflow = 'scroll' }}) end)");
            let (_scratch, installed) = module("scroll", &script);
            let mut instance = Instance::start(0, &widget(), installed, None, None);
            assert!(instance.draw(&font(), &LiveCache::default(), Drawing::Cpu).is_some());
            assert_eq!(instance.wants_frame(), scrolls, "{title}");
        }
    }

    #[test]
    fn text_options_that_dont_go_together_are_errors() {
        for (options, says) in [
            ("{ overflow = 'wrap' }", "overflow needs size"),
            ("{ size = 40, lines = 2 }", "lines only works with overflow = \"wrap\""),
            ("{ size = 40, overflow = 'scroll', min_font_size = 8 }", "min_font_size only works with overflow = \"shrink\""),
            ("{ size = 40, overflow = 'fade' }", "is not ellipsis, shrink, wrap, scroll or clip"),
        ] {
            let script = format!("script.on_draw(function(ui) ui:text('x', {options}) end)");
            let (_scratch, installed) = module("text-options", &script);
            let mut instance = Instance::start(0, &widget(), installed, None, None);
            instance.draw(&font(), &LiveCache::default(), Drawing::Cpu);
            assert!(instance.error().is_some_and(|e| e.contains(says)), "{options}: {:?}", instance.error());
        }
    }

    #[test]
    fn print_goes_where_it_is_sent_and_errors_can_be_read() {
        let printed = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = Rc::clone(&printed);
        let print: Print = Rc::new(move |line| sink.borrow_mut().push(line));
        let script = "print('hello', 2, true)
script.on_draw(function() error('boom') end)";
        let (_scratch, installed) = module("print", script);
        let mut instance = Instance::start(0, &widget(), installed, None, Some(print));
        assert_eq!(*printed.borrow(), ["hello	2	true"]);
        assert_eq!(instance.error(), None);
        instance.draw(&font(), &LiveCache::default(), Drawing::Cpu);
        assert!(instance.error().is_some_and(|e| e.contains("boom")));
    }

    #[test]
    fn every_example_widget_starts_and_draws() {
        let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/widgets");
        let mut seen = 0;
        for entry in fs::read_dir(&examples).unwrap() {
            let folder = entry.unwrap().path();
            if !folder.join("keyboard.luau").is_file() {
                continue;
            }
            let out = std::env::temp_dir().join(format!("glassdeck-example-{}-{}.deck", seen, std::process::id()));
            let package = pack_folder(&folder, &out).unwrap().write_board(&out.with_extension("board"), |_| unreachable!("it's a widget"), glassdeck_package::BoardPictures::AsTheyAre).unwrap();
            let id = package.id().clone();
            let modified = fs::metadata(&out).unwrap().modified().unwrap();
            let placed = PlacedWidget { package: id, placement: Placement { x: 0, y: 0, w: 320, h: 160 } };
            let mut instance = Instance::start(0, &placed, Installed { package: Rc::new(package), modified }, None, None);
            instance.draw(&font(), &LiveCache::default(), Drawing::Cpu);
            assert!(matches!(instance.run, Run::Running(_)), "{} doesn't run", folder.display());
            drop(instance);
            fs::remove_file(&out).unwrap();
            fs::remove_file(out.with_extension("board")).unwrap();
            seen += 1;
        }
        assert_eq!(seen, 7);
    }

    fn rmpv_map_n(n: u8) -> Vec<u8> {
        vec![0x81, 0xa1, b'n', n]
    }
}
