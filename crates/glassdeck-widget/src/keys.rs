//! The keys a script draws, and what it does when they're pressed: a key set's actions, or a layer's own.
//! Each shown key draws like a tiny widget.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use fontdue::Font;
use glassdeck_key_layers::{Options, Shown, Slot};
use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use glassdeck_layout::usage::SendUsage;
use glassdeck_luau::events::Event;
use glassdeck_luau::keyboard::{KeyboardStart, KeyboardVm, start_keyboard};
use glassdeck_luau::messages::{ScriptMessages, Sending};
use glassdeck_luau::options::{KeySetConfig, KeySetScript, Panel, Secrets, Resolved, Values, options_table};
use glassdeck_luau::{LuaResultExt, PackageResources, Print, ResourceRef, ScriptError, Vm, strict};
use glassdeck_package::{Board, Format, Package, ResourceKind};
use mlua::{Function, Lua, Table};
use resvg::tiny_skia::Pixmap;

use crate::Installed;
use crate::draw::{self, Measurer, ResourceCache};
use crate::run::{PackageScript, ScriptRun};
use crate::text::Scrolls;
use crate::ui::Ui;
use crate::vectors::vector;

/// A key on the keyboard, and what the keyboard calls it now.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedKey {
    pub id: KeyId,
    pub label: String,
}

/// One of this set's actions or visuals, on the key a layer put it on.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownKey {
    pub slot: usize,
    pub on: NamedKey,
    /// The action's or visual's id in the set
    pub id: String,
    pub options: Arc<Options>,
    pub set_options: Arc<Options>,
    pub size: (u32, u32),
}

impl ShownKey {
    /// Whether at most the label differs, so the key goes on and only draws again.
    pub fn goes_on_as(&self, next: &Self) -> bool {
        let labelled = Self { on: NamedKey { label: next.on.label.clone(), ..self.on.clone() }, ..self.clone() };
        labelled == *next
    }
}

/// The keys of `view` that layers placed, by key set. `label` gives the keyboard's own label for a slot, and
/// `size_of` how big its key is drawn, for the slots that are.
pub fn placed_keys(view: &[Shown], variant: Variant, label: impl Fn(Slot) -> String, size_of: impl Fn(usize) -> Option<(u32, u32)>) -> BTreeMap<String, Vec<ShownKey>> {
    let mut by_set = BTreeMap::<String, Vec<ShownKey>>::new();
    for (slot, shown) in view.iter().enumerate() {
        if let Shown::Placed(p) = shown
            && let Some(size) = size_of(slot)
            && let (Some(id), Some(named)) = (KeyId::at(slot, variant), Slot::new(slot))
        {
            let on = NamedKey { id, label: label(named) };
            let key = ShownKey { slot, on, id: p.key.0.clone(), options: Arc::clone(&p.options), set_options: Arc::clone(&p.set_options), size };
            by_set.entry(p.set.0.clone()).or_default().push(key);
        }
    }
    by_set
}

/// A press or release a key set's script asked the PC to get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeySend {
    pub usage: SendUsage,
    pub down: bool,
}

/// What `package`'s `config.luau` declares; nothing without one.
pub(crate) fn read_config<F: Format>(package: &Package<F>) -> Result<KeySetConfig> {
    match package.options_script()? {
        Some(source) => KeySetScript::new(&source).first_pass().context("running config.luau"),
        None => Ok(KeySetConfig { panel: Panel { items: Vec::new() }, actions: Vec::new() }),
    }
}

/// The stored options that no longer fit their package, each with why. Their defaults apply.
#[derive(Debug, Default, PartialEq)]
#[must_use]
pub struct DroppedOptions(pub Vec<String>);

impl DroppedOptions {
    /// The values to use. `owner`: whose options they are.
    pub(crate) fn values_of(&mut self, resolved: Resolved, owner: &str) -> Values {
        self.0.extend(resolved.dropped.into_iter().map(|why| format!("{owner}: {why}")));
        resolved.values
    }
}

/// A package whose script has keys on the keyboard, as long as `R` runs.
pub struct KeysScript<R> {
    pub(crate) installed: Installed,
    pub(crate) run: ScriptRun<R>,
    presses: SharedPresses,
}

impl<R> PackageScript for KeysScript<R> {
    fn installed(&self) -> &Installed {
        &self.installed
    }

    fn error(&self) -> Option<&ScriptError> {
        self.run.error()
    }

    fn crash(&self) -> Option<&ScriptError> {
        self.run.crash()
    }

    fn take_stop(&mut self) -> Option<ScriptError> {
        self.run.take_stop()
    }

    fn block(&mut self, error: &str) {
        self.run.block(error);
    }
}

impl<R: AsRef<Keys> + AsMut<Keys>> KeysScript<R> {
    /// Never fails: one whose script can't start shows nothing, and `error` says why.
    pub(crate) fn start_as(installed: Installed, start: impl FnOnce(&Rc<Board>, &SharedPresses) -> Result<R>) -> Self {
        let presses = SharedPresses::default();
        let run = ScriptRun::start(|| start(&installed.package, &presses));
        Self { installed, run, presses }
    }

    /// One that isn't run, because its package is blocked.
    pub(crate) fn blocked_as(installed: Installed, error: &str) -> Self {
        Self { run: ScriptRun::blocked(error), installed, presses: SharedPresses::default() }
    }

    pub fn press(&mut self, slot: usize, down: bool) {
        self.run.with(|running| running.as_mut().press(slot, down));
    }

    pub fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) {
        self.run.with(|running| running.as_mut().tick(now, frame_dt));
    }

    pub fn next_timer(&self) -> Option<Instant> {
        let keys = self.run.running()?.as_ref();
        keys.vm.next_timer().into_iter().chain(keys.shown.values().filter_map(|shown| shown.ui.redraw_at())).min()
    }

    pub fn wants_frame(&self) -> bool {
        self.run.running().is_some_and(|running| running.as_ref().shown.values().any(|shown| shown.ui.wants_frame()))
    }

    /// The new look of each shown key that asked for a redraw, by slot.
    pub fn draw(&mut self, font: &Font) -> Vec<(ShownKey, Pixmap)> {
        let package = Rc::clone(&self.installed.package);
        self.run.with(|running| running.as_mut().draw(&package, font)).unwrap_or_default()
    }

    /// The presses the script asked for since the last call. Once it has stopped, whatever it held is let go.
    pub fn take_sends(&mut self) -> Vec<KeySend> {
        let mut presses = self.presses.borrow_mut();
        if self.run.error().is_some() {
            presses.let_go();
        }
        std::mem::take(&mut presses.sends)
    }

    /// The presses it asked for, and the release of whatever it still holds, as it's about to be dropped.
    pub(crate) fn let_go(mut self) -> Vec<KeySend> {
        self.presses.borrow_mut().let_go();
        self.take_sends()
    }
}

/// What the script pressed. Kept outside the run, so keys held by a script that stopped are let go.
#[derive(Default)]
pub(crate) struct Presses {
    sends: Vec<KeySend>,
    held: BTreeSet<SendUsageKey>,
}

pub(crate) type SharedPresses = Rc<RefCell<Presses>>;

impl Presses {
    fn send(&mut self, usage: SendUsage) {
        self.sends.extend([KeySend { usage, down: true }, KeySend { usage, down: false }]);
    }

    fn hold(&mut self, usage: SendUsage) {
        if self.held.insert(usage_key(usage)) {
            self.sends.push(KeySend { usage, down: true });
        }
    }

    fn release(&mut self, usage: SendUsage) {
        if self.held.remove(&usage_key(usage)) {
            self.sends.push(KeySend { usage, down: false });
        }
    }

    fn let_go(&mut self) {
        let held = std::mem::take(&mut self.held);
        self.sends.extend(held.into_iter().map(|key| KeySend { usage: usage_of(key), down: false }));
    }
}

/// `SendUsage` as an ordered key, for the held set.
type SendUsageKey = (u8, u16);

fn usage_key(usage: SendUsage) -> SendUsageKey {
    match usage {
        SendUsage::Key(key) => (0, u16::from(key)),
        SendUsage::Consumer(usage) => (1, usage),
    }
}

fn usage_of((page, usage): SendUsageKey) -> SendUsage {
    match page {
        0 => SendUsage::Key(usage as u8),
        _ => SendUsage::Consumer(usage),
    }
}

/// The keys a running script has on the keyboard. Field order matters: the Lua values drop before the VM
/// that owns them.
pub struct Keys {
    shown: BTreeMap<usize, RunningKey>,
    /// The keys being held, by slot. Each gets its release, also when it isn't shown any more by then.
    held: BTreeMap<usize, HeldKey>,
    /// By slot and action. Kept while a key isn't shown, so what the script asks of a `key` from before still
    /// reaches the one that's shown next.
    uis: BTreeMap<(usize, String), Ui>,
    handlers: SharedHandlers,
    redraw_all: Rc<Cell<bool>>,
    kinds: KeyKinds,
    vm: Vm,
}

struct HeldKey {
    /// The action's or visual's id
    id: String,
    table: Table,
}

/// What a key can be, with the options of each.
pub(crate) struct KeyKinds {
    /// `script.actions`, by id
    actions: BTreeMap<String, Panel>,
    /// The ids of what's shown without a script handling it, which has no options
    visuals: BTreeSet<String>,
}

impl KeyKinds {
    pub fn new(config: &KeySetConfig, visuals: impl IntoIterator<Item = String>) -> Self {
        let actions = config.actions.iter().map(|action| (action.id.clone(), action.panel.clone())).collect();
        Self { actions, visuals: visuals.into_iter().collect() }
    }

    fn panel(&self, id: &str) -> Result<Panel> {
        match self.actions.get(id) {
            Some(panel) => Ok(panel.clone()),
            None if self.visuals.contains(id) => Ok(Panel { items: Vec::new() }),
            None => bail!("there is no action or visual {id}"),
        }
    }
}

/// One shown key's own state. Field order matters: the Lua values drop before the VM does.
struct RunningKey {
    key: ShownKey,
    table: Table,
    ui: Ui,
    images: ResourceCache,
    scrolls: Scrolls,
}

/// What `script.actions.<id>` was given, for every key with that action. A designed key only has `draw`.
#[derive(Default)]
struct Handlers {
    pressed: Option<Function>,
    released: Option<Function>,
    draw: Option<Function>,
}

/// By the action's or designed key's id.
type SharedHandlers = Rc<RefCell<BTreeMap<String, Handlers>>>;

impl Keys {
    /// Runs the package's `keyboard.luau` for the first time, with `script.actions` and everything to draw
    /// keys with, besides what `install` adds.
    pub(crate) fn start<F: Format>(
        package: &Rc<Package<F>>,
        kinds: KeyKinds,
        presses: &SharedPresses,
        print: Print,
        events: &[&Event],
        install: impl FnOnce(&Vm, &Table) -> Result<()>,
    ) -> Result<(Self, ScriptMessages)> {
        let handlers = SharedHandlers::default();
        let redraw_all = Rc::new(Cell::new(false));
        let source = package.keyboard_script()?.unwrap_or_default();
        let bridge = package.bridge_script()?;
        let start = KeyboardStart { source: &source, bridge: bridge.as_deref(), sending: Sending::Nothing, print, live: false };
        let KeyboardVm { vm, messages, .. } = start_keyboard(start, events, |vm, api| {
            let lua = vm.lua();
            lua.globals().set("path", crate::path::path_api(lua)?).lua_context("installing path")?;
            lua.globals().set("sprite", crate::sprite::sprite_api(lua, PackageResources::of(package))?).lua_context("installing sprite")?;
            install_actions(lua, api, &kinds, &handlers)?;
            install_redraw(lua, api, &redraw_all)?;
            let keyboard = lua.globals().get("keyboard").lua_context("finding keyboard")?;
            install_send(lua, &keyboard, presses)?;
            install(vm, api)?;
            vm.install_resources(api, ResourceKind::Keyboard, &[], &PackageResources::of(package))
        })?;
        Ok((Self { shown: BTreeMap::new(), held: BTreeMap::new(), uis: BTreeMap::new(), handlers, redraw_all, kinds, vm }, messages))
    }

    pub(crate) fn vm(&self) -> &Vm {
        &self.vm
    }

    /// The function that sets what draws `id`, as `script.actions.<id>.on_draw` does.
    pub(crate) fn on_draw(&self, id: &str) -> Result<Function> {
        setter(self.vm.lua(), &self.handlers, id, |handlers, draw| handlers.draw = Some(draw))
    }

    /// Starts the keys newly shown and stops the ones no longer shown or shown differently.
    pub(crate) fn show(&mut self, keys: Vec<ShownKey>, dropped: &mut DroppedOptions) -> Result<()> {
        let wanted: BTreeMap<usize, ShownKey> = keys.into_iter().map(|key| (key.slot, key)).collect();
        for (_, gone) in self.shown.extract_if(.., |slot, shown| !wanted.get(slot).is_some_and(|key| shown.key.goes_on_as(key))) {
            // Its animations end here. The key shown next starts its own.
            gone.ui.take_frames();
        }
        for (slot, key) in wanted {
            match self.shown.get_mut(&slot) {
                Some(shown) => shown.relabel(key)?,
                None => {
                    let shown = self.create(key, dropped)?;
                    self.shown.insert(slot, shown);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn press(&mut self, slot: usize, down: bool) -> Result<()> {
        if !down {
            let Some(key) = self.held.remove(&slot) else { return Ok(()) };
            return self.call(&key, "on_released", |handlers| handlers.released.clone());
        }
        let Some(shown) = self.shown.get(&slot) else { return Ok(()) };
        let key = HeldKey { id: shown.key.id.clone(), table: shown.table.clone() };
        self.call(&key, "on_pressed", |handlers| handlers.pressed.clone())?;
        self.held.insert(slot, key);
        Ok(())
    }

    fn call(&self, key: &HeldKey, name: &str, handler: impl FnOnce(&Handlers) -> Option<Function>) -> Result<()> {
        let Some(handler) = self.handlers.borrow().get(&key.id).and_then(handler) else { return Ok(()) };
        self.vm.call::<()>(&handler, key.table.clone()).with_context(|| format!("in {}'s {name}", key.id))
    }

    pub(crate) fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) -> Result<()> {
        self.vm.run_due_timers(now)?;
        for shown in self.shown.values() {
            shown.ui.redraw_if_due(now);
            if let Some(dt) = frame_dt {
                for frame in shown.ui.take_frames() {
                    self.vm.call::<()>(&frame, dt.as_secs_f64())?;
                    shown.ui.request_redraw();
                }
            }
        }
        Ok(())
    }

    pub(crate) fn draw(&mut self, package: &Rc<Board>, font: &Font) -> Result<Vec<(ShownKey, Pixmap)>> {
        if self.redraw_all.take() {
            self.shown.values().for_each(|shown| shown.ui.request_redraw());
        }
        let read = |resource: &ResourceRef| match resource {
            ResourceRef::Packaged(packaged) => Ok(package.resource(packaged).map(Some)?),
            ResourceRef::Live(_) => Ok(None),
        };
        let vm = &self.vm;
        let now = Instant::now();
        let mut drawn = Vec::new();
        for shown in self.shown.values_mut() {
            if !shown.ui.take_redraw() {
                continue;
            }
            let on_draw = self.handlers.borrow().get(&shown.key.id).and_then(|h| h.draw.clone());
            let commands = match on_draw {
                Some(on_draw) => {
                    let (ui, table) = (shown.ui.clone(), shown.table.clone());
                    let call = |draw: &Function, size| vm.call::<()>(draw, size);
                    let mut measure = Measurer { font, images: &mut shown.images, read: &read };
                    shown.ui.run_draw(&mut measure, &call, || vm.call::<()>(&on_draw, (table, ui)).with_context(|| format!("in {}'s on_draw", shown.key.id)))?
                }
                None => Vec::new(),
            };
            let pixmap = draw::render(&commands, shown.key.size, font, &mut shown.images, &read, &mut shown.scrolls, now)?;
            drawn.push((shown.key.clone(), pixmap));
        }
        Ok(drawn)
    }

    fn create(&mut self, key: ShownKey, dropped: &mut DroppedOptions) -> Result<RunningKey> {
        let panel = &self.kinds.panel(&key.id)?;
        let values = dropped.values_of(panel.resolve_stored(&*key.options), &format!("action {}", key.id));
        let lua = self.vm.lua();
        let (w, h) = key.size;
        let ui = self.uis.entry((key.slot, key.id.clone())).or_insert_with(|| Ui::new(w, h)).clone();
        ui.resize(w, h);
        ui.request_redraw();
        let table = key_table(lua, &ui, &key)?;
        table.raw_set("options", options_table(lua, panel, &values, &Secrets::new())?).lua_context("filling key.options")?;
        Ok(RunningKey { key, table, ui, images: ResourceCache::new(), scrolls: Scrolls::default() })
    }
}

impl RunningKey {
    /// Gives the script the key's new label, if it changed, and draws the key again.
    fn relabel(&mut self, key: ShownKey) -> Result<()> {
        if self.key == key {
            return Ok(());
        }
        self.table.raw_set("label", key.on.label.as_str()).lua_context("changing key.label")?;
        self.key = key;
        self.ui.request_redraw();
        Ok(())
    }
}

type SetHandler = fn(&mut Handlers, Function);

fn setter(lua: &Lua, handlers: &SharedHandlers, id: &str, set: SetHandler) -> Result<Function> {
    let (handlers, id) = (Rc::clone(handlers), id.to_owned());
    lua.create_function(move |_, callback: Function| {
        set(handlers.borrow_mut().entry(id.clone()).or_default(), callback);
        Ok(())
    })
    .lua_context("creating a key's handlers")
}

/// `script.actions.<id>` for each action `config.luau` declares: `on_pressed`, `on_released` and `on_draw`. An
/// undeclared one is an error naming the declared ones.
fn install_actions(lua: &Lua, api: &Table, kinds: &KeyKinds, handlers: &SharedHandlers) -> Result<()> {
    let actions = lua.create_table().lua_context("creating script.actions")?;
    let setters: [(&str, SetHandler); 3] =
        [("on_pressed", |h, f| h.pressed = Some(f)), ("on_released", |h, f| h.released = Some(f)), ("on_draw", |h, f| h.draw = Some(f))];
    for id in kinds.actions.keys() {
        let entry = lua.create_table().lua_context("creating script.actions")?;
        for (name, set) in setters {
            entry.raw_set(name, setter(lua, handlers, id, set)?).lua_context("creating script.actions")?;
        }
        actions.raw_set(id.as_str(), entry).lua_context("creating script.actions")?;
    }
    let ids = kinds.actions.keys().cloned().collect();
    strict(lua, &actions, ids, |id, known| format!("script.actions.{id} isn't an action config.luau declares with action(...) (it declares: {known})"))?;
    api.raw_set("actions", actions).lua_context("installing script.actions")
}

/// `script.redraw`, which redraws every shown key of the set.
fn install_redraw(lua: &Lua, api: &Table, redraw_all: &Rc<Cell<bool>>) -> Result<()> {
    let asked = Rc::clone(redraw_all);
    let redraw = lua
        .create_function(move |_, ()| {
            asked.set(true);
            Ok(())
        })
        .lua_context("creating script.redraw")?;
    api.raw_set("redraw", redraw).lua_context("installing script.redraw")
}

/// What the key called `id` sends the PC.
fn sent_by(id: &str) -> mlua::Result<SendUsage> {
    let key = KeyId::parse(id).map_err(|why| mlua::Error::runtime(why.to_string()))?;
    key.sends().ok_or_else(|| mlua::Error::runtime(format!("{key} can't be sent: the keyboard handles Fn itself")))
}

type Pressing = fn(&mut Presses, SendUsage);

/// `keyboard.send`, `keyboard.hold` and `keyboard.release`.
fn install_send(lua: &Lua, keyboard: &Table, presses: &SharedPresses) -> Result<()> {
    let functions: [(&str, Pressing); 3] = [("send", Presses::send), ("hold", Presses::hold), ("release", Presses::release)];
    for (name, press) in functions {
        let presses = Rc::clone(presses);
        let function = lua
            .create_function(move |_, id: String| {
                press(&mut presses.borrow_mut(), sent_by(&id)?);
                Ok(())
            })
            .lua_context("creating keyboard's functions")?;
        keyboard.raw_set(name, function).lua_context("installing keyboard's functions")?;
    }
    Ok(())
}

/// The `key` a shown key's handlers get, before its options.
fn key_table(lua: &Lua, ui: &Ui, ShownKey { on, size: (w, h), .. }: &ShownKey) -> Result<Table> {
    let (w, h) = (*w, *h);
    let table = lua.create_table().lua_context("creating a key")?;
    table.raw_set("id", on.id.as_str()).lua_context("creating key.id")?;
    table.raw_set("label", on.label.as_str()).lua_context("creating key.label")?;
    table.raw_set("size", vector((w as f32, h as f32))).lua_context("creating key.size")?;
    let redrawn = ui.clone();
    let redraw = lua.create_function(move |_, ()| {
        redrawn.request_redraw();
        Ok(())
    });
    let framed = ui.clone();
    let request_frame = lua.create_function(move |_, callback: Function| {
        framed.request_frame(callback);
        Ok(())
    });
    for (name, function) in [("redraw", redraw), ("request_frame", request_frame)] {
        table.raw_set(name, function.lua_context("creating a key")?).lua_context("creating a key")?;
    }
    Ok(table)
}
