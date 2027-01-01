//! The placed widgets' modules: a thread that runs each placed module's `keyboard.luau` and hands the
//! compositor changes to put on the key layer. Profile and module changes are picked up while running.

mod controller;
pub mod flat;
mod installed;
mod key_sets;
mod layers;
mod outside;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use fontdue::Font;
use glassdeck_luau::placement::{Placement, PlacedWidget, check_widgets};
use glassdeck_package::{Board, PackageType, QualifiedId};
use serde::{Deserialize, Serialize};

use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_luau::LiveName;
use glassdeck_widget::{Drawing, Drawn, Installed, Instance, LiveCache, PackageScript};

use glassdeck_proto::ScriptTarget;

use crate::blocked::BlockedPackages;
use crate::key_caps::{ControllerWanted, KeyCaps, LayersWanted, ShownScripts};
use crate::layers_running::LayersRunning;
use crate::scanner_out::ScannerOut;
use crate::script_log::ScriptLog;
use crate::unfinished_start::Start;
use crate::platform::Doorbell;
use crate::upstream::Upstream;
use crate::whole_file;
use controller::Controllers;
use outside::{Outside, ReceiverSide};
use glassdeck_proto::ScriptKind;
use key_sets::KeySets;
use layers::Layers;

/// How often the profile and module folder are checked for changes.
const RESCAN: Duration = Duration::from_secs(1);
const FRAME: Duration = Duration::from_micros(16_667);

/// A change to the key layer, in panel pixels.
pub enum Change {
    /// A key's new label: premultiplied ARGB, row by row
    Label { at: Rect, pixels: Vec<u32> },
    /// A widget's new look. Higher layers go on top, and they can overlap.
    Put { layer: u32, at: Rect, look: Drawn },
    Remove { layer: u32 },
}

impl Change {
    /// Whether this one makes `older` pointless
    fn replaces(&self, older: &Self) -> bool {
        match (self, older) {
            (Self::Label { at, .. }, Self::Label { at: older, .. }) => at == older,
            (Self::Put { layer, .. } | Self::Remove { layer }, Self::Put { layer: older, .. } | Self::Remove { layer: older }) => layer == older,
            _ => false,
        }
    }
}

/// The first layer a label goes on: past any instance's number, so labels draw over every widget.
#[cfg_attr(windows, allow(dead_code, reason = "only the keyboard draws labels as layers"))]
const FIRST_LABEL_LAYER: u32 = 1 << 31;

/// What a change does to the key layer's layers, where widgets and the labels over them are drawn alike.
#[cfg_attr(windows, allow(dead_code, reason = "only the keyboard draws labels as layers"))]
pub enum LayerChange {
    Put { layer: u32, at: Rect, look: Drawn },
    Remove { layer: u32 },
}

/// Gives each place a label goes its own layer, above every widget, so a label replaces what was at its place.
#[derive(Default)]
#[cfg_attr(windows, allow(dead_code, reason = "only the keyboard draws labels as layers"))]
pub struct LabelLayers {
    places: Vec<Rect>,
}

#[cfg_attr(windows, allow(dead_code, reason = "only the keyboard draws labels as layers"))]
impl LabelLayers {
    /// The change on the key layer's layers; a label's place gets a layer the first time it's seen.
    pub fn layer_change(&mut self, change: Change) -> LayerChange {
        match change {
            Change::Label { at, pixels } => LayerChange::Put { layer: self.layer_at(at), at, look: Drawn::Pixels(pixels) },
            Change::Put { layer, at, look } => LayerChange::Put { layer, at, look },
            Change::Remove { layer } => LayerChange::Remove { layer },
        }
    }

    fn layer_at(&mut self, at: Rect) -> u32 {
        let index = self.places.iter().position(|place| *place == at).unwrap_or_else(|| {
            self.places.push(at);
            self.places.len() - 1
        });
        FIRST_LABEL_LAYER + u32::try_from(index).expect("far fewer label places than layers")
    }
}

/// Changes waiting for the compositor, without those a newer one replaces.
pub struct Changes {
    waiting: Mutex<Vec<Change>>,
    doorbell: Arc<Doorbell>,
}

impl Changes {
    pub fn new(doorbell: Arc<Doorbell>) -> Self {
        Self { waiting: Mutex::new(Vec::new()), doorbell }
    }

    pub fn put(&self, change: Change) {
        let mut waiting = self.waiting.lock().expect("changes poisoned");
        waiting.retain(|older| !change.replaces(older));
        waiting.push(change);
        drop(waiting);
        self.doorbell.ring();
    }

    pub fn take(&self) -> Vec<Change> {
        std::mem::take(&mut *self.waiting.lock().expect("changes poisoned"))
    }
}

#[cfg(test)]
mod change_tests {
    use super::*;

    fn label(x: u32) -> Change {
        Change::Label { at: Rect { x, y: 0, w: 1, h: 1 }, pixels: vec![0] }
    }

    fn put(layer: u32, x: u32) -> Change {
        Change::Put { layer, at: Rect { x, y: 0, w: 1, h: 1 }, look: Drawn::Pixels(vec![0]) }
    }

    fn layer_of(change: LayerChange) -> u32 {
        match change {
            LayerChange::Put { layer, .. } | LayerChange::Remove { layer } => layer,
        }
    }

    #[test]
    fn labels_go_over_every_widget_and_one_place_keeps_its_layer() {
        let mut layers = LabelLayers::default();
        let first = layer_of(layers.layer_change(label(0)));
        let second = layer_of(layers.layer_change(label(5)));
        assert!(first > u32::from(u16::MAX) && second > u32::from(u16::MAX));
        assert_ne!(first, second);
        assert_eq!(layer_of(layers.layer_change(label(0))), first);
        assert_eq!(layer_of(layers.layer_change(put(7, 0))), 7);
    }

    #[test]
    fn only_a_change_to_the_same_thing_replaces_one() {
        let remove = |layer| Change::Remove { layer };
        assert!(put(1, 0).replaces(&put(1, 9)) && put(1, 0).replaces(&remove(1)));
        assert!(remove(1).replaces(&put(1, 0)) && remove(1).replaces(&remove(1)));
        assert!(label(4).replaces(&label(4)) && !label(4).replaces(&label(5)));
        // Widgets can be in the same place, so only the layer counts.
        assert!(!put(1, 0).replaces(&put(2, 0)) && !remove(1).replaces(&put(2, 0)));
        assert!(!put(1, 4).replaces(&label(4)) && !label(4).replaces(&put(1, 4)));
    }
}

/// The keyboard's own record of the widget layout, in its state folder
const LAYOUT_FILE: &str = "widgets.json";

pub enum Input {
    Data {
        instance: u16,
        payload: Vec<u8>,
    },
    /// A message from the instance's host half, for its `bridge.on_<message>`.
    Message {
        instance: u16,
        message: u16,
        payload: Vec<u8>,
    },
    /// A resource the instance's host half made; empty `data` removes it.
    Resource {
        instance: u16,
        name: String,
        data: Vec<u8>,
    },
    /// The host's new layout: run these, in order, and remember them.
    SetWidgets(Vec<PlacedWidget>),
    /// More packages are blocked
    BlockedChanged,
    /// The keys the layers show now whose script draws them
    ShownKeys(ShownScripts),
    /// A shown key of `package`, a key set or a layer, went down or up
    KeyPress {
        package: String,
        slot: usize,
        down: bool,
    },
    /// Which layers are on, for their own scripts
    Layers(LayersWanted),
    /// A message from the host half of that run of a layer, for its `bridge.on_<message>`
    LayerMessage {
        run: u32,
        message: u16,
        payload: Vec<u8>,
    },
    /// The host half of that run of a layer failed
    LayerFailed {
        run: u32,
        error: String,
    },
    /// The theme's controller, and the Controlled layers' names it switches
    Controller(ControllerWanted),
    /// A message from the controller's host half, for its `bridge.on_<message>`
    ControllerMessage {
        kind: ScriptKind,
        message: u16,
        payload: Vec<u8>,
    },
}

pub struct Config {
    pub packages: PathBuf,
    /// Where the keyboard keeps its own state: the widget layout, here
    pub state: PathBuf,
    pub start: Start,
    pub font: &'static Font,
    /// Whether widgets go to the compositor as pixels or as scenes for its GPU
    pub drawing: Drawing,
    pub blocked: Arc<BlockedPackages>,
    /// Where key sets' keys put what they draw
    pub caps: Arc<Mutex<KeyCaps>>,
    /// Where key sets' keys send keys to the PC
    pub scanner: Arc<ScannerOut>,
    pub script_log: Arc<ScriptLog>,
    pub layers: Arc<LayersRunning>,
}

/// What the scripts' thread needs to run them.
struct Scripts {
    packages: PathBuf,
    font: &'static Font,
    drawing: Drawing,
}

pub fn start(config: Config, inputs: Receiver<Input>, changes: Arc<Changes>, upstream: Arc<Upstream>) -> Result<()> {
    thread::Builder::new().name("widgets".into()).spawn(move || {
        let (scripts, layout, outside) = split(config, changes, upstream);
        Host::new(scripts, layout, Box::new(outside)).run(inputs)
    })?;
    Ok(())
}

/// What the scripts need, the layout they start with, and the rest of the receiver as they reach it.
fn split(config: Config, changes: Arc<Changes>, upstream: Arc<Upstream>) -> (Scripts, Vec<PlacedWidget>, ReceiverSide) {
    let Config { packages, state, start, font, drawing, blocked, caps, scanner, script_log, layers } = config;
    let layout = match start {
        Start::Remembered => read_layout(&state).unwrap_or_else(|e| {
            eprintln!("error: forgetting the saved widget layout: {e:#}");
            Vec::new()
        }),
        Start::Bare => Vec::new(),
    };
    (Scripts { packages, font, drawing }, layout, ReceiverSide { changes, upstream, blocked, caps, scanner, script_log, layers, state })
}

struct Host {
    config: Scripts,
    /// The only way the scripts reach the rest of the receiver
    outside: Box<dyn Outside>,
    instances: Vec<Instance>,
    /// What the host last asked for, kept across restarts
    layout: Vec<PlacedWidget>,
    /// The widget packages the last scan saw, to notice installs.
    seen: Option<Vec<(PathBuf, SystemTime)>>,
    last_frame: Option<Instant>,
    /// When the widgets last drew, so a burst of inputs draws once per frame
    last_publish: Option<Instant>,
    /// Inputs or timers arrived since the last draw
    draw_due: bool,
    /// Each instance's live resources, by its number in the layout.
    live: HashMap<u16, LiveCache>,
    /// Each instance's latest options, by its number in the layout, given again when it restarts
    options: HashMap<u16, Vec<u8>>,
    key_sets: KeySets,
    layers: Layers,
    controllers: Controllers,
}

impl Host {
    fn new(config: Scripts, layout: Vec<PlacedWidget>, outside: Box<dyn Outside>) -> Self {
        let key_sets = KeySets::new();
        let controllers = Controllers::new();
        Self {
            config,
            outside,
            instances: Vec::new(),
            layout,
            seen: None,
            last_frame: None,
            last_publish: None,
            draw_due: true,
            live: HashMap::new(),
            options: HashMap::new(),
            key_sets,
            layers: Layers::default(),
            controllers,
        }
    }

    fn run(mut self, inputs: Receiver<Input>) {
        let mut next_scan = Instant::now();
        loop {
            let now = Instant::now();
            if now >= next_scan {
                self.rescan();
                next_scan = now + RESCAN;
            }
            let wake = self.next_wake().map_or(next_scan, |at| at.min(next_scan));
            match inputs.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(input) => self.handle(input),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            loop {
                match inputs.try_recv() {
                    Ok(input) => self.handle(input),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            self.draw_due = true;
            let now = Instant::now();
            if self.last_publish.is_none_or(|at| now >= at + FRAME) {
                self.tick(now);
                self.publish();
                self.last_publish = Some(now);
                self.draw_due = false;
            }
            self.block_crashed();
            self.log_stops();
            self.send_messages();
        }
    }

    /// Blocks packages that crashed on an API that doesn't promise to run them.
    fn block_crashed(&mut self) {
        let mut added = false;
        for script in scripts(&mut self.instances, &mut self.key_sets, &mut self.layers, &mut self.controllers) {
            let board = &script.installed().package;
            if let Some(error) = script.crash()
                && let Some(package) = board.unpromised()
                && self.outside.blocked_error(board).is_none()
            {
                added |= self.outside.crashed(&package, &error.to_string());
            }
        }
        if added {
            self.stop_blocked();
        }
    }

    fn log_stops(&mut self) {
        for script in scripts(&mut self.instances, &mut self.key_sets, &mut self.layers, &mut self.controllers) {
            log_stop(script, &*self.outside);
        }
    }

    /// Stops every script whose package is blocked, such as another copy of a widget that crashed.
    fn stop_blocked(&mut self) {
        for script in scripts(&mut self.instances, &mut self.key_sets, &mut self.layers, &mut self.controllers) {
            if script.error().is_none()
                && let Some(error) = self.outside.blocked_error(&script.installed().package)
            {
                script.block(&error);
            }
        }
    }

    fn start_instance(&self, widget: &PlacedWidget, installed: Installed, saved: Option<Vec<u8>>) -> Instance {
        match self.outside.blocked_error(&installed.package) {
            Some(error) => Instance::blocked(widget, installed, &error),
            None => {
                let print = self.outside.script_log(installed.package.id().as_str()).printer();
                Instance::start(widget, installed, saved, print)
            }
        }
    }

    /// What its `script.on_unload` gave back, for the widget that takes its place.
    fn unload(&self, instance: Instance) -> Option<Vec<u8>> {
        let package = instance.installed().package.id().clone();
        let left = instance.unload();
        if let Some(error) = left.error {
            self.outside.script_log(package.as_str()).stopped(error.to_string());
        }
        left.saved
    }

    /// What each widget's script sent its host half.
    fn send_messages(&mut self) {
        for (instance, running) in self.instances.iter_mut().enumerate() {
            let instance = u16::try_from(instance).expect("layouts hold at most u16::MAX widgets");
            for sent in running.take_messages() {
                self.outside.script_message(ScriptTarget::Widget(instance), sent.message, sent.payload);
            }
        }
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Data { instance, payload } => match self.instances.get_mut(usize::from(instance)) {
                Some(target) => {
                    target.deliver_options(&payload);
                    self.options.insert(instance, payload);
                }
                None => eprintln!("error: options for widget {instance}, but the profile has {}", self.instances.len()),
            },
            Input::Message { instance, message, payload } => match self.instances.get_mut(usize::from(instance)) {
                Some(target) => target.deliver_message(message, &payload),
                None => eprintln!("error: a message for widget {instance}, but the profile has {}", self.instances.len()),
            },
            Input::Resource { instance, name, data } => self.store_live(instance, &name, data),
            Input::SetWidgets(layout) => self.set_layout(layout),
            Input::BlockedChanged => self.stop_blocked(),
            Input::ShownKeys(shown) => {
                let (layers, key_sets): (ShownScripts, ShownScripts) = shown.into_iter().partition(|(package, _)| is_layer(package));
                self.key_sets.show(key_sets, &self.config.packages, &*self.outside);
                self.layers.show(&layers, &*self.outside);
            }
            Input::KeyPress { package, slot, down } if is_layer(&package) => self.layers.press(&package, slot, down),
            Input::KeyPress { package, slot, down } => self.key_sets.press(&package, slot, down),
            Input::Layers(wanted) => self.layers.want(wanted, &self.config.packages, &*self.outside),
            Input::LayerMessage { run, message, payload } => self.layers.message(run, message, &payload),
            Input::LayerFailed { run, error } => self.layers.host_failed(run, error, &*self.outside),
            Input::Controller(wanted) => self.controllers.want(wanted, &self.config.packages, &*self.outside),
            Input::ControllerMessage { kind, message, payload } => self.controllers.message(kind, message, payload),
        }
    }

    fn next_wake(&self) -> Option<Instant> {
        let timers = self.instances.iter().filter_map(Instance::next_timer).chain(self.key_sets.next_timer()).chain(self.layers.next_timer()).chain(self.controllers.next_timer()).min();
        let frame = self.wants_frame().then(|| self.last_frame.map_or_else(Instant::now, |at| at + FRAME));
        let held_draw = self.draw_due.then(|| self.last_publish.map_or_else(Instant::now, |at| at + FRAME));
        timers.into_iter().chain(frame).chain(held_draw).min()
    }

    fn wants_frame(&self) -> bool {
        self.instances.iter().any(Instance::wants_frame) || self.key_sets.wants_frame() || self.layers.wants_frame()
    }

    fn tick(&mut self, now: Instant) {
        let animating = self.wants_frame();
        let frame_dt = match (animating, self.last_frame) {
            (false, _) => {
                self.last_frame = None;
                None
            }
            (true, None) => Some(FRAME),
            (true, Some(last)) if now >= last + FRAME => Some(now - last),
            (true, Some(_)) => None,
        };
        if frame_dt.is_some() {
            self.last_frame = Some(now);
        }
        for instance in &mut self.instances {
            instance.tick(now, frame_dt);
        }
        self.key_sets.tick(now, frame_dt);
        self.layers.tick(now, frame_dt);
        self.controllers.tick(now);
    }

    fn publish(&mut self) {
        let none = LiveCache::default();
        for (instance, running) in self.instances.iter_mut().enumerate() {
            let live = u16::try_from(instance).ok().and_then(|instance| self.live.get(&instance)).unwrap_or(&none);
            if let Some(look) = running.draw(self.config.font, live, self.config.drawing) {
                if let Some(times) = look.times {
                    println!("widget {instance} ({}): {times}", running.package);
                }
                let Placement { x, y, w, h } = running.placement;
                self.outside.put(Change::Put { layer: layer_of(instance), at: Rect { x, y, w, h }, look: look.drawn });
            }
        }
        self.key_sets.publish(self.config.font, &*self.outside);
        self.layers.publish(self.config.font, &*self.outside);
        self.controllers.publish(&*self.outside);
    }

    /// Kept by instance number, not in the instance, so a resource that arrives before its widget
    /// starts, or across a restart, is still there to draw.
    fn store_live(&mut self, instance: u16, name: &str, data: Vec<u8>) {
        let stored = LiveName::parse(name).and_then(|name| {
            let dropped = self.live.entry(instance).or_default().put(name.clone(), data)?;
            Ok(dropped.into_iter().chain([name]).collect::<Vec<_>>())
        });
        match stored {
            Ok(changed) => {
                if let Some(target) = self.instances.get_mut(usize::from(instance)) {
                    target.live_changed(&changed);
                }
            }
            Err(e) => eprintln!("error: widget {instance}: live resource: {e:#}"),
        }
    }

    fn take_down(&self, instance: usize) {
        self.outside.put(Change::Remove { layer: layer_of(instance) });
    }

    /// Saves a new layout from the host and runs it; an unchanged one isn't written again.
    fn set_layout(&mut self, layout: Vec<PlacedWidget>) {
        if layout == self.layout {
            return;
        }
        self.outside.remember_layout(&layout);
        self.layout = layout;
        self.seen = None;
        self.rescan();
    }

    fn rescan(&mut self) {
        let snapshot = self.snapshot();
        if self.seen.as_ref() == Some(&snapshot) {
            return;
        }
        self.seen = Some(snapshot);
        self.key_sets.reload(&self.config.packages, &*self.outside);
        self.layers.reload(&self.config.packages, &*self.outside);
        self.controllers.reload(&self.config.packages, &*self.outside);
        match self.load() {
            Ok(packages) => self.apply(self.layout.clone(), packages),
            Err(e) => {
                eprintln!("error: widgets: {e:#}");
                self.apply(Vec::new(), HashMap::new());
            }
        }
    }

    fn snapshot(&self) -> Vec<(PathBuf, SystemTime)> {
        let modified = |path: &Path| fs::metadata(path).and_then(|m| m.modified()).ok();
        let mut packages: Vec<(PathBuf, SystemTime)> = fs::read_dir(&self.config.packages)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| Board::is_file(path))
            .filter_map(|path| modified(&path).map(|at| (path, at)))
            .collect();
        packages.sort();
        packages
    }

    /// The installed widget packages, once the layout checks out against them.
    fn load(&self) -> Result<HashMap<QualifiedId, Installed>> {
        let mut packages: HashMap<QualifiedId, Installed> = HashMap::new();
        let folder = &self.config.packages;
        let entries = fs::read_dir(folder).with_context(|| format!("reading the packages folder {}", folder.display()))?;
        for entry in entries {
            let path = entry?.path();
            if !Board::is_file(&path) {
                continue;
            }
            let opened = fs::metadata(&path)
                .and_then(|m| m.modified())
                .map_err(anyhow::Error::from)
                .and_then(|modified| Ok(Installed { package: Rc::new(Board::open(&path)?), modified }));
            match opened {
                Ok(installed) if installed.package.manifest().widget().is_some() => {
                    packages.insert(installed.package.id().clone(), installed);
                }
                Ok(_) => {}
                Err(e) => eprintln!("error: {e:#}"),
            }
        }
        check_widgets(&self.layout, |id| packages.get(id).and_then(|i| i.package.manifest().widget().copied()))?;
        println!("Widgets: {} placed from {} installed widget packages", self.layout.len(), packages.len());
        Ok(packages)
    }

    /// Keeps instances whose module didn't change, telling them about moves and resizes. Others restart,
    /// carrying over what `unload` saved and the latest options when it is the same module.
    fn apply(&mut self, layout: Vec<PlacedWidget>, packages: HashMap<QualifiedId, Installed>) {
        let mut old: Vec<Option<Instance>> = std::mem::take(&mut self.instances).into_iter().map(Some).collect();
        for (instance, widget) in layout.iter().enumerate() {
            let installed = packages[&widget.package].clone();
            let previous = old.get_mut(instance).and_then(Option::take);
            let running = match previous {
                Some(mut kept) if kept.package == widget.package.as_str() && kept.installed().same_version(&installed) => {
                    if kept.placement != widget.placement {
                        self.take_down(instance);
                        match (kept.placement.w, kept.placement.h) == (widget.placement.w, widget.placement.h) {
                            true => kept.move_to(widget.placement),
                            false => kept.resize(widget.placement),
                        }
                    }
                    kept
                }
                Some(replaced) => {
                    self.take_down(instance);
                    let same_module = replaced.package == widget.package.as_str();
                    let saved = self.unload(replaced);
                    let mut started = self.start_instance(widget, installed, if same_module { saved } else { None });
                    let number = u16::try_from(instance).expect("layouts hold at most u16::MAX widgets");
                    if !same_module {
                        self.options.remove(&number);
                    } else if let Some(options) = self.options.get(&number) {
                        started.deliver_options(options);
                    }
                    started
                }
                None => self.start_instance(widget, installed, None),
            };
            self.instances.push(running);
        }
        for (instance, removed) in old.into_iter().enumerate() {
            let Some(removed) = removed else { continue };
            self.take_down(instance);
            self.unload(removed);
        }
        let count = self.instances.len();
        self.live.retain(|instance, _| usize::from(*instance) < count);
        self.options.retain(|instance, _| usize::from(*instance) < count);
    }
}

/// Every package script there is.
fn scripts<'a>(
    instances: &'a mut [Instance],
    key_sets: &'a mut KeySets,
    layers: &'a mut Layers,
    controllers: &'a mut Controllers,
) -> impl Iterator<Item = &'a mut dyn PackageScript> {
    instances.iter_mut().map(|instance| instance as &mut dyn PackageScript).chain(key_sets.scripts()).chain(layers.scripts()).chain(controllers.script())
}

/// Logs why `script` stopped, once.
fn log_stop(script: &mut dyn PackageScript, outside: &dyn Outside) {
    if let Some(error) = script.take_stop() {
        outside.script_log(script.installed().package.id().as_str()).stopped(error.to_string());
    }
}

fn is_layer(package: &str) -> bool {
    QualifiedId::parse(package).is_ok_and(|id| id.package_type() == PackageType::Layer)
}

/// Widgets later in the layout go on top.
fn layer_of(instance: usize) -> u32 {
    u32::try_from(instance).expect("layouts hold at most u16::MAX widgets")
}

#[derive(Serialize, Deserialize)]
struct SavedWidget {
    package: String,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

fn read_layout(state: &Path) -> Result<Vec<PlacedWidget>> {
    let path = state.join(LAYOUT_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let saved: Vec<SavedWidget> = serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    saved
        .into_iter()
        .map(|w| Ok(PlacedWidget { package: QualifiedId::parse(&w.package)?, placement: Placement { x: w.x, y: w.y, w: w.w, h: w.h } }))
        .collect()
}

/// The remembered widgets' board files.
pub fn remembered_boards(state: &Path) -> Result<Vec<String>> {
    Ok(read_layout(state)?.iter().map(|placed| Board::file_name(&placed.package)).collect())
}

fn write_layout(state: &Path, layout: &[PlacedWidget]) -> Result<()> {
    fs::create_dir_all(state).with_context(|| format!("creating {}", state.display()))?;
    let saved: Vec<SavedWidget> = layout
        .iter()
        .map(|w| SavedWidget { package: w.package.to_string(), x: w.placement.x, y: w.placement.y, w: w.placement.w, h: w.placement.h })
        .collect();
    whole_file::write(&state.join(LAYOUT_FILE), &serde_json::to_vec(&saved)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILS_ON_A_TIMER: &str = "script.on_draw(function(ui) end) script.every(1, function() error('gone') end)";
    const WORKS: &str = "script.on_draw(function(ui) end)";
    const NEVER_ENDS: &str = "script.on_draw(function(ui) while true do end end)";

    struct Keyboard {
        folder: PathBuf,
        blocked: Arc<BlockedPackages>,
        host: Host,
    }

    impl Drop for Keyboard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn install(folder: &Path, api: &str, script: &str) {
        let source = folder.join("source");
        fs::create_dir_all(&source).unwrap();
        let manifest = r#"{ "format": 1, "api": "API", "id": "local.user.old", "title": "Old", "version": "1.0.0", "type": "widget", "details": { "format": 1, "size": { "w": 64, "h": 32 } } }"#;
        fs::write(source.join("manifest.json"), manifest.replace("API", api)).unwrap();
        fs::write(source.join("keyboard.luau"), script).unwrap();
        let deck = glassdeck_package::pack_folder(&source, &folder.join("old.deck")).unwrap();
        fs::create_dir_all(folder.join("packages")).unwrap();
        deck.write_board(&folder.join("packages").join(Board::file_name(deck.id())), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
    }

    fn start(folder: &Path) -> (Arc<BlockedPackages>, Host) {
        start_with(folder, Start::Remembered)
    }

    fn start_with(folder: &Path, start: Start) -> (Arc<BlockedPackages>, Host) {
        let blocked = Arc::new(BlockedPackages::open(&folder.join("state"), Arc::default()));
        let changes = Arc::new(Changes::new(Arc::new(Doorbell::new().unwrap())));
        let keymap = glassdeck_layout::keymap::Keymap::default_for(glassdeck_layout::Variant::Ansi);
        let scanner = Arc::new(ScannerOut::default());
        let caps = KeyCaps::start(None, keymap, Arc::clone(&changes), Arc::clone(&scanner), std::sync::mpsc::channel().0, &folder.join("state"), start);
        let config = Config {
            packages: folder.join("packages"),
            state: folder.join("state"),
            start,
            font: glassdeck_widget::built_in_font(),
            drawing: Drawing::Cpu,
            blocked: Arc::clone(&blocked),
            caps: Arc::new(Mutex::new(caps)),
            scanner,
            script_log: Arc::default(),
            layers: Arc::new(LayersRunning::new(Arc::default())),
        };
        let (scripts, layout, outside) = split(config, changes, Arc::default());
        (blocked, Host::new(scripts, layout, Box::new(outside)))
    }

    #[test]
    fn a_bare_start_runs_no_remembered_widgets_and_keeps_them_for_the_next() {
        let keyboard = keyboard("bare-start", "0.3.0", FAILS_ON_A_TIMER);
        let layout_file = keyboard.folder.join("state").join(LAYOUT_FILE);
        let saved = fs::read(&layout_file).unwrap();

        let (_, bare) = start_with(&keyboard.folder, Start::Bare);
        assert!(bare.layout.is_empty());
        assert_eq!(fs::read(&layout_file).unwrap(), saved);

        let (_, remembered) = start_with(&keyboard.folder, Start::Remembered);
        assert_eq!(remembered.layout.len(), 2);
    }

    /// With two copies of a widget made for `api`
    fn keyboard(name: &str, api: &str, script: &str) -> Keyboard {
        let folder = std::env::temp_dir().join(format!("glassdeck-receiver-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        install(&folder, api, script);
        let (blocked, mut host) = start(&folder);
        let at = |x| PlacedWidget { package: QualifiedId::parse("widget.local.user.old").unwrap(), placement: Placement { x, y: 0, w: 64, h: 32 } };
        host.set_layout(vec![at(0), at(100)]);
        Keyboard { folder, blocked, host }
    }

    fn errors(host: &Host) -> Vec<bool> {
        host.instances.iter().map(|instance| instance.error().is_some()).collect()
    }

    #[test]
    fn an_older_widget_runs_until_it_crashes_then_every_copy_stops_until_its_edited() {
        let Keyboard { folder, blocked, host } = &mut keyboard("crash", "0.1.0", FAILS_ON_A_TIMER);
        assert_eq!(errors(host), [false, false], "it's tried");
        host.instances[0].tick(Instant::now() + Duration::from_secs(5), None);
        assert_eq!(errors(host), [true, false]);
        host.block_crashed();
        assert_eq!(errors(host), [true, true]);
        let glassdeck_proto::Message::Blocked { packages } = blocked.message() else { panic!("not what's blocked") };
        assert_eq!((packages.len(), packages[0].made_for.as_str()), (1, "0.1.0"));
        assert!(packages[0].error.contains("gone"), "{packages:?}");

        let (_, mut restarted) = start(folder);
        restarted.rescan();
        assert_eq!(errors(&restarted), [true, true], "it's still blocked after a restart");

        install(folder, "0.1.0", WORKS);
        restarted.seen = None;
        restarted.rescan();
        assert_eq!(errors(&restarted), [false, false], "it was edited, so it's tried again");
    }

    #[test]
    fn what_a_widget_prints_and_why_it_stops_goes_in_the_log_once() {
        let script = "print('ready', 3)\nscript.on_draw(function(ui) end)\nscript.every(1, function() error('gone') end)";
        let Keyboard { host, .. } = &mut keyboard("log", "0.3.0", script);
        let stopped = host.instances.pop().expect("a second copy");
        drop(stopped);
        host.log_stops();
        host.instances[0].tick(Instant::now() + Duration::from_secs(5), None);
        host.log_stops();
        host.log_stops();
        let lines = host.outside.script_log("widget.local.user.old").waiting_lines();
        let printed = "widget.local.user.old Print ready\t3";
        assert_eq!(lines[..2], [printed, printed]);
        assert!(lines[2].contains("Error") && lines[2].contains("keyboard.luau:3: gone"), "{lines:?}");
        assert_eq!(lines.len(), 3, "{lines:?}");
    }

    #[test]
    fn a_widget_that_was_on_while_starts_kept_stopping_isnt_run_until_its_edited() {
        let Keyboard { folder, blocked, host } = &mut keyboard("stopped-starts", "0.3.0", WORKS);
        let board = Board::open(&folder.join("packages").join(Board::file_name(&host.layout[0].package))).unwrap();
        assert!(blocked.stopped_starts(&board));
        assert!(!blocked.stopped_starts(&board), "it's already blocked");
        host.handle(Input::BlockedChanged);
        assert_eq!(errors(host), [true, true]);
        let glassdeck_proto::Message::Blocked { packages } = blocked.message() else { unreachable!() };
        assert_eq!((packages[0].made_for.as_str(), packages[0].crashed_on.as_str()), ("0.3.0", glassdeck_package::API.to_string().as_str()));

        install(folder, "0.3.0", "script.on_draw(function(ui) end) -- edited");
        host.seen = None;
        host.rescan();
        assert_eq!(errors(host), [false, false]);
    }

    #[test]
    fn a_crash_doesnt_block_a_package_thats_promised_to_work_or_one_that_took_too_long() {
        let mut promised = keyboard("promised", "0.3.0", FAILS_ON_A_TIMER);
        promised.host.instances[0].tick(Instant::now() + Duration::from_secs(5), None);
        let mut slow = keyboard("slow", "0.1.0", NEVER_ENDS);
        slow.host.instances[0].draw(glassdeck_widget::built_in_font(), &LiveCache::default(), Drawing::Cpu);
        for keyboard in [&mut promised, &mut slow] {
            keyboard.host.block_crashed();
            assert_eq!(errors(&keyboard.host), [true, false]);
            assert_eq!(keyboard.blocked.message(), glassdeck_proto::Message::Blocked { packages: vec![] });
        }
    }

    #[test]
    fn a_restarted_widget_hears_its_latest_options_again_as_all_changed() {
        const HEARS: &str = "script.on_draw(function(ui) end) script.on_options(function(o, changed) if o.n == 5 and changed.n then error('heard 5') end end)";
        let Keyboard { folder, host, .. } = &mut keyboard("options", "0.3.0", WORKS);
        let mut sent = vec![0x82, 0xa7];
        sent.extend(b"options");
        sent.extend([0x81, 0xa1, b'n', 5, 0xa7]);
        sent.extend(b"changed");
        sent.extend([0x81, 0xa1, b'n', 0xc2]);
        host.handle(Input::Data { instance: 0, payload: sent });
        assert_eq!(errors(host), [false, false]);

        install(folder, "0.3.0", HEARS);
        host.seen = None;
        host.rescan();
        assert_eq!(errors(host), [true, false], "only the first one had options");
        assert!(host.instances[0].error().is_some_and(|error| error.message.contains("heard 5")), "{:?}", host.instances[0].error());
    }

    #[test]
    fn what_the_host_has_blocked_stops() {
        let mut keyboard = keyboard("heard", "0.1.0", WORKS);
        let package = keyboard.host.instances[0].installed().package.unpromised().unwrap();
        let wire = package.crashed("host.luau broke").to_wire();
        let edited = glassdeck_proto::BlockedPackage { deck: "another".into(), ..wire.clone() };
        assert!(keyboard.blocked.heard(&[edited]));
        keyboard.host.handle(Input::BlockedChanged);
        assert_eq!(errors(&keyboard.host), [false, false], "another version was blocked");
        assert!(keyboard.blocked.heard(std::slice::from_ref(&wire)) && !keyboard.blocked.heard(&[wire]));
        keyboard.host.handle(Input::BlockedChanged);
        assert_eq!(errors(&keyboard.host), [true, true]);
    }
}
