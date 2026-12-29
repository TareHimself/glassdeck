//! A key set: one package's `keyboard.luau` in its own VM. Its `config.luau` declares the actions and
//! their options; `keyboard.luau` handles each as `script.actions.<id>`, and every key a layer puts one
//! on draws like a tiny widget.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use fontdue::Font;
use glassdeck_key_layers::doc::{DeclaredKey, DeclaredKeys};
use glassdeck_key_layers::{Options, Shown, Slot};
use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use glassdeck_layout::usage::SendUsage;
use glassdeck_luau::events::Event;
use glassdeck_luau::keyboard::{KeyboardStart, KeyboardVm, start_keyboard};
use glassdeck_luau::messages::Sending;
use glassdeck_luau::options::{KeySetConfig, KeySetScript, Panel, Secrets, Values, current_changed_table, options_table, read_values};
use glassdeck_luau::{LuaResultExt, PackageResources, Print, ResourceRef, Vm, strict};
use glassdeck_package::{Board, Format, Kind, Package, ResourceKind, SpriteFile, path_key};
use mlua::{Function, Lua, MultiValue, Table, Value};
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

/// What `package` declares: its `config.luau`'s actions, and its designed keys, which are visuals.
pub fn declare<F: Format>(package: &Rc<Package<F>>) -> Result<DeclaredKeys> {
    Ok(Declared::read(package)?.keys())
}

/// What a set declares: `config.luau`'s actions with their options, and the manifest's designed keys.
struct Declared {
    config: KeySetConfig,
    designed: Vec<(String, String)>,
}

impl Declared {
    fn read<F: Format>(package: &Rc<Package<F>>) -> Result<Self> {
        let config = match package.options_script()? {
            Some(source) => KeySetScript::new(&source).first_pass().context("running config.luau")?,
            None => KeySetConfig { panel: Panel { items: Vec::new() }, actions: Vec::new() },
        };
        let designed = match &package.manifest().kind {
            Kind::KeySet(details) => details.designed.iter().map(|key| (key.id.clone(), key.title.clone())).collect(),
            _ => Vec::new(),
        };
        for (id, _) in &designed {
            ensure!(config.action(id).is_none(), "the designed key {id} has the id of an action config.luau declares");
        }
        Ok(Self { config, designed })
    }

    fn keys(&self) -> DeclaredKeys {
        let scripted = self.config.actions.iter().map(|action| (action.id.clone(), DeclaredKey::Action { title: action.title.clone(), prevents_default: action.prevents_default }));
        let designed = self.designed.iter().map(|(id, title)| (id.clone(), DeclaredKey::Visual { title: title.clone() }));
        scripted.chain(designed).collect()
    }

    fn ids(&self) -> impl Iterator<Item = &str> {
        self.config.actions.iter().map(|action| action.id.as_str()).chain(self.designed.iter().map(|(id, _)| id.as_str()))
    }

    /// The options each placed `id` has; a designed key has none.
    fn panel(&self, id: &str) -> Result<Panel> {
        if let Some(action) = self.config.action(id) {
            return Ok(action.panel.clone());
        }
        ensure!(self.designed.iter().any(|(designed, _)| designed == id), "the set has no action or visual {id}");
        Ok(Panel { items: Vec::new() })
    }
}

pub struct KeySet {
    installed: Installed,
    run: ScriptRun<Running>,
    presses: SharedPresses,
}

impl PackageScript for KeySet {
    fn installed(&self) -> &Installed {
        &self.installed
    }

    fn error(&self) -> Option<&str> {
        self.run.error()
    }

    fn crash(&self) -> Option<&str> {
        self.run.crash()
    }

    fn take_stop(&mut self) -> Option<String> {
        self.run.take_stop()
    }

    fn block(&mut self, error: &str) {
        self.run.block(error);
    }
}

/// What the script pressed. Kept outside the run, so keys held by a script that stopped are let go.
#[derive(Default)]
struct Presses {
    sends: Vec<KeySend>,
    held: BTreeSet<SendUsageKey>,
}

type SharedPresses = Rc<RefCell<Presses>>;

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

struct Running {
    live: Live,
    shown: BTreeMap<usize, RunningKey>,
    /// The set options `script.on_options` last got
    set_values: Option<Values>,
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

/// Field order matters: the Lua values drop before the VM that owns them.
struct Live {
    declared: Declared,
    handlers: SharedHandlers,
    options: Event,
    redraw_all: Rc<Cell<bool>>,
    vm: Vm,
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

impl KeySet {
    /// Never fails: a set whose script can't start shows nothing and logs why. `print` takes what the
    /// script prints, instead of the process's own output.
    pub fn start(installed: Installed, print: Option<Print>) -> Self {
        let presses = SharedPresses::default();
        let run = ScriptRun::start(label(&installed), || Ok(Running { live: Live::start(&installed.package, &presses, print)?, shown: BTreeMap::new(), set_values: None }));
        Self { installed, run, presses }
    }

    /// One that isn't run, because its package is blocked.
    pub fn blocked(installed: Installed, error: &str) -> Self {
        Self { run: ScriptRun::blocked(label(&installed), error), installed, presses: SharedPresses::default() }
    }

    /// Starts the keys newly shown and stops the ones no longer shown or shown differently.
    pub fn show(&mut self, keys: Vec<ShownKey>) {
        self.run.with(|running| running.show(keys));
    }

    pub fn press(&mut self, slot: usize, down: bool) {
        self.run.with(|running| running.press(slot, down));
    }

    pub fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) {
        self.run.with(|running| running.tick(now, frame_dt));
    }

    pub fn next_timer(&self) -> Option<Instant> {
        let running = self.run.running()?;
        running.live.vm.next_timer().into_iter().chain(running.shown.values().filter_map(|shown| shown.ui.redraw_at())).min()
    }

    /// One key's look, pressed or not, from a set started just for it.
    pub fn draw_alone(installed: Installed, key: ShownKey, pressed: bool, font: &Font) -> Result<Pixmap> {
        let mut set = Self::start(installed, None);
        let slot = key.slot;
        set.show(vec![key]);
        if pressed {
            set.press(slot, true);
        }
        let drawn = set.draw(font).pop();
        if let Some(error) = set.error() {
            bail!("{error}");
        }
        drawn.map(|(_, pixmap)| pixmap).context("the key drew nothing")
    }

    /// Each key's first look, for previews: one run of the set, each key in its own slot.
    pub fn draw_each(installed: Installed, keys: Vec<ShownKey>, font: &Font) -> Result<Vec<(String, Pixmap)>> {
        let mut set = Self::start(installed, None);
        let names: BTreeMap<usize, String> = keys.iter().map(|k| (k.slot, k.id.clone())).collect();
        set.show(keys);
        let drawn = set.draw(font);
        if let Some(error) = set.error() {
            bail!("{error}");
        }
        Ok(drawn.into_iter().filter_map(|(shown, pixmap)| names.get(&shown.slot).map(|name| (name.clone(), pixmap))).collect())
    }

    pub fn wants_frame(&self) -> bool {
        self.run.running().is_some_and(|running| running.shown.values().any(|shown| shown.ui.wants_frame()))
    }

    /// The new look of each shown key that asked for a redraw, by slot.
    pub fn draw(&mut self, font: &Font) -> Vec<(ShownKey, Pixmap)> {
        let package = Rc::clone(&self.installed.package);
        self.run.with(|running| running.draw(&package, font)).unwrap_or_default()
    }

    /// The presses the script asked for since the last call. Once it has stopped, whatever it held is let go.
    pub fn take_sends(&mut self) -> Vec<KeySend> {
        let mut presses = self.presses.borrow_mut();
        if self.run.error().is_some() {
            presses.let_go();
        }
        std::mem::take(&mut presses.sends)
    }

    /// Stops every key, then lets go of whatever the script still holds.
    pub fn unload(mut self) -> Vec<KeySend> {
        self.show(Vec::new());
        self.presses.borrow_mut().let_go();
        self.take_sends()
    }
}

fn label(installed: &Installed) -> String {
    format!("key set {}", installed.package.id())
}

impl Running {
    fn show(&mut self, keys: Vec<ShownKey>) -> Result<()> {
        let wanted: BTreeMap<usize, ShownKey> = keys.into_iter().map(|key| (key.slot, key)).collect();
        if let Some(first) = wanted.values().next() {
            self.give_set_options(&first.set_options)?;
        }
        self.shown.retain(|slot, shown| wanted.get(slot).is_some_and(|key| shown.key.goes_on_as(key)));
        for (slot, key) in wanted {
            match self.shown.get_mut(&slot) {
                Some(shown) => shown.relabel(key)?,
                None => {
                    let shown = self.live.create(key)?;
                    self.shown.insert(slot, shown);
                }
            }
        }
        Ok(())
    }

    /// Hands `script.on_options` the set's options when they're new: one set of values for the whole set,
    /// from its first shown key's layer.
    fn give_set_options(&mut self, stored: &Options) -> Result<()> {
        let panel = &self.live.declared.config.panel;
        let label = format!("key set {}", self.live.declared.ids().next().unwrap_or_default());
        let values = panel.resolve(&read_values(&label, panel, stored.iter())).values;
        let changed: Option<BTreeSet<String>> = match &self.set_values {
            Some(before) if *before == values => return Ok(()),
            Some(before) => Some(values.iter().filter(|(path, value)| before.get(*path) != Some(*value)).map(|(path, _)| path.clone()).collect()),
            None => None,
        };
        self.set_values = Some(values.clone());
        let Some(callback) = self.live.options.callback() else { return Ok(()) };
        let lua = self.live.vm.lua();
        let options = options_table(lua, panel, &values, &Secrets::new())?;
        let changed = current_changed_table(lua, panel, changed.as_ref())?;
        self.live.vm.call::<()>(&callback, (options, changed)).context("in script.on_options")
    }

    fn press(&mut self, slot: usize, down: bool) -> Result<()> {
        let Some(shown) = self.shown.get(&slot) else { return Ok(()) };
        let handler = {
            let handlers = self.live.handlers.borrow();
            let handlers = handlers.get(&shown.key.id);
            if down { handlers.and_then(|h| h.pressed.clone()) } else { handlers.and_then(|h| h.released.clone()) }
        };
        if let Some(handler) = handler {
            let which = if down { "on_pressed" } else { "on_released" };
            self.live.vm.call::<()>(&handler, shown.table.clone()).with_context(|| format!("in {}'s {which}", shown.key.id))?;
        }
        Ok(())
    }

    fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) -> Result<()> {
        self.live.vm.run_due_timers(now)?;
        for shown in self.shown.values() {
            shown.ui.redraw_if_due(now);
            if let Some(dt) = frame_dt {
                for frame in shown.ui.take_frames() {
                    self.live.vm.call::<()>(&frame, dt.as_secs_f64())?;
                    shown.ui.request_redraw();
                }
            }
        }
        Ok(())
    }

    fn draw(&mut self, package: &Rc<Board>, font: &Font) -> Result<Vec<(ShownKey, Pixmap)>> {
        if self.live.redraw_all.take() {
            self.shown.values().for_each(|shown| shown.ui.request_redraw());
        }
        let read = |resource: &ResourceRef| match resource {
            ResourceRef::Packaged(packaged) => package.resource(packaged).map(Some),
            ResourceRef::Live(_) => Ok(None),
        };
        let vm = &self.live.vm;
        let now = Instant::now();
        let mut drawn = Vec::new();
        for shown in self.shown.values_mut() {
            if !shown.ui.take_redraw() {
                continue;
            }
            let on_draw = self.live.handlers.borrow().get(&shown.key.id).and_then(|h| h.draw.clone());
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

impl Live {
    fn start<F: Format>(package: &Rc<Package<F>>, presses: &SharedPresses, print: Option<Print>) -> Result<Self> {
        let declared = Declared::read(package)?;
        let source = package.keyboard_script()?.unwrap_or_default();
        let bridge = package.bridge_script()?;
        let handlers = Rc::new(RefCell::new(declared.ids().map(|id| (id.to_owned(), Handlers::default())).collect::<BTreeMap<_, _>>()));
        let options = Event::new("options");
        let redraw_all = Rc::new(Cell::new(false));
        let start = KeyboardStart { source: &source, bridge: bridge.as_deref(), sending: Sending::Nothing, print, live: false };
        let KeyboardVm { vm, .. } = start_keyboard(start, &[&options], |vm, api| {
            let lua = vm.lua();
            lua.globals().set("path", crate::path::path_api(lua)?).lua_context("installing path")?;
            lua.globals().set("sprite", crate::sprite::sprite_api(lua, PackageResources::of(package))?).lua_context("installing sprite")?;
            install_actions(lua, api, &declared.config, &handlers)?;
            install_redraw(lua, api, &redraw_all)?;
            let keyboard = lua.globals().get("keyboard").lua_context("finding keyboard")?;
            install_send(lua, &keyboard, presses)?;
            install_old_names(lua, api)?;
            vm.install_resources(api, ResourceKind::Keyboard, &[], &PackageResources::of(package))
        })?;
        draw_designed(&vm, package, &handlers)?;
        Ok(Self { declared, handlers, options, redraw_all, vm })
    }

    fn create(&self, key: ShownKey) -> Result<RunningKey> {
        let panel = self.declared.panel(&key.id)?;
        let label = format!("action {}", key.id);
        let values = panel.resolve(&read_values(&label, &panel, key.options.iter())).values;
        let lua = self.vm.lua();
        let ui = Ui::new(key.size.0, key.size.1);
        let table = key_table(lua, &ui, &key)?;
        table.raw_set("options", options_table(lua, &panel, &values, &Secrets::new())?).lua_context("filling key.options")?;
        Ok(RunningKey { key, table, ui, images: ResourceCache::new(), scrolls: Scrolls::default() })
    }
}

/// Draws each designed key's look, the way `keyboard.luau` draws an action.
const DESIGNED_KEYS: &str = r#"
local ICON_SHARE = 0.5
return function(designed)
    for _, d in designed do
        local look = script.resources
        for part in string.gmatch(d.path, "[^.]+") do
            look = look[part]
        end
        local animation = if d.sprite then sprite.auto(look) else nil
        local tint = if d.tint then color.hex(d.tint) else nil
        local shown_at = {}
        d.on_draw(function(key, ui)
            if animation then
                shown_at[key] = shown_at[key] or os.clock()
                ui:sprite(animation, { time = os.clock() - shown_at[key], size = key.size, tint = tint })
            elseif d.icon then
                ui:image(look, { size = key.size * ICON_SHARE, offset = key.size * 0.5, pivot = 0.5, tint = tint })
            else
                ui:image(look, { size = key.size, tint = tint })
            end
        end)
    end
end
"#;

fn draw_designed<F: Format>(vm: &Vm, package: &Rc<Package<F>>, handlers: &SharedHandlers) -> Result<()> {
    let Kind::KeySet(details) = &package.manifest().kind else { return Ok(()) };
    if details.designed.is_empty() {
        return Ok(());
    }
    let resources = package.resources(ResourceKind::Keyboard);
    let lua = vm.lua();
    let list = lua.create_table().lua_context("listing designed keys")?;
    for key in &details.designed {
        ensure!(resources.iter().any(|name| name.as_str() == key.look), "the designed key {} shows {}, which isn't one of its resources", key.id, key.look);
        let sprite = matches!(SpriteFile::of(&key.look), Some(SpriteFile::Sheet { .. }));
        let entry = lua.create_table().lua_context("listing designed keys")?;
        entry.raw_set("on_draw", setter(lua, handlers, &key.id, |h, f| h.draw = Some(f))?).lua_context("listing designed keys")?;
        entry.raw_set("path", path_key(&key.look)).lua_context("listing designed keys")?;
        entry.raw_set("sprite", sprite).lua_context("listing designed keys")?;
        entry.raw_set("icon", key.look.ends_with(".svg")).lua_context("listing designed keys")?;
        entry.raw_set("tint", key.tint.as_deref()).lua_context("listing designed keys")?;
        list.raw_push(entry).lua_context("listing designed keys")?;
    }
    let declare: Function = vm.load(DESIGNED_KEYS, "designed keys")?;
    vm.call::<()>(&declare, list).context("drawing the designed keys")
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

/// `script.actions.<id>` for each action `config` declares: `on_pressed`, `on_released` and `on_draw`. An
/// undeclared one is an error naming the declared ones.
fn install_actions(lua: &Lua, api: &Table, config: &KeySetConfig, handlers: &SharedHandlers) -> Result<()> {
    let actions = lua.create_table().lua_context("creating script.actions")?;
    let setters: [(&str, SetHandler); 3] =
        [("on_pressed", |h, f| h.pressed = Some(f)), ("on_released", |h, f| h.released = Some(f)), ("on_draw", |h, f| h.draw = Some(f))];
    for action in &config.actions {
        let entry = lua.create_table().lua_context("creating script.actions")?;
        for (name, set) in setters {
            entry.raw_set(name, setter(lua, handlers, &action.id, set)?).lua_context("creating script.actions")?;
        }
        actions.raw_set(action.id.as_str(), entry).lua_context("creating script.actions")?;
    }
    let ids = config.actions.iter().map(|action| action.id.clone()).collect();
    strict(lua, &actions, ids, |id, known| format!("script.actions.{id} isn't an action config.luau declares with action(...) (it declares: {known})"))?;
    api.raw_set("actions", actions).lua_context("installing script.actions")
}

/// `script.keys`, `script.send`, `script.hold` and `script.release`, which only say what to write instead.
fn install_old_names(lua: &Lua, api: &Table) -> Result<()> {
    let meta = api.metatable().context("script has no metatable")?;
    let others: Function = meta.raw_get("__index").lua_context("finding script's names")?;
    let index = lua.create_function(move |_, (script, name): (Value, Value)| match &name {
        // Reading it fails, because a loop over an empty table would do nothing and say nothing
        Value::String(text) if *text == "keys" => Err(mlua::Error::runtime("script.keys is now script.actions, as in script.actions.play")),
        _ => others.call::<Value>((script, name)),
    });
    meta.raw_set("__index", index.lua_context("creating script's old names")?).lua_context("installing script's old names")?;
    for name in ["send", "hold", "release"] {
        let old = lua
            .create_function(move |_, _: MultiValue| -> mlua::Result<()> {
                Err(mlua::Error::runtime(format!("script.{name} is now keyboard.{name}, as in keyboard.{name}(keyboard.keys.F13)")))
            })
            .lua_context("creating script's old names")?;
        api.raw_set(name, old).lua_context("installing script's old names")?;
    }
    Ok(())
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

    fn key_set(name: &str, config: &str, script: &str) -> (Scratch, Installed) {
        designed_set(name, Some(config), script, "[]", &[])
    }

    /// `designed`: the manifest's designed keys as JSON. `files`: keyboard resources and their bytes.
    fn designed_set(name: &str, config: Option<&str>, script: &str, designed: &str, files: &[(&str, &[u8])]) -> (Scratch, Installed) {
        let dir = std::env::temp_dir().join(format!("glassdeck-key-set-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let manifest = format!(
            r#"{{ "format": 1, "api": "0.3.0", "id": "local.user.test", "title": "Test", "version": "1.0.0", "type": "key_set", "details": {{ "format": 1, "designed": {designed} }} }}"#
        );
        fs::write(dir.join("src/manifest.json"), manifest).unwrap();
        fs::write(dir.join("src/keyboard.luau"), script).unwrap();
        if let Some(config) = config {
            fs::write(dir.join("src/config.luau"), config).unwrap();
        }
        for (file, bytes) in files {
            let path = dir.join("src/assets/keyboard").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let package = pack_folder(&dir.join("src"), &dir.join("keys.deck")).unwrap();
        let package = package.write_board(&dir.join("keys.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
        let modified = fs::metadata(package.path().unwrap()).unwrap().modified().unwrap();
        (Scratch(dir), Installed { package: Rc::new(package), modified })
    }

    const CONFIG: &str = r##"
        option("pressed_width", field.number(10))
        action("play", "Play", { prevents_default = true }, function()
            option("color", field.text("#ff0000"))
        end)
        action("shift", "Shift")
    "##;

    const PLAY: &str = r##"
        local down = false
        local wide = 10
        script.on_options(function(options)
            wide = options.pressed_width
        end)
        script.actions.play.on_draw(function(key, ui)
            local width = if down then wide else ui.size.x / 2
            ui:rect({ size = vector.create(width, ui.size.y), fill = color.hex(key.options.color) })
        end)
        script.actions.play.on_pressed(function(key)
            down = true
            keyboard.send(keyboard.keys.PlayPause)
            key.redraw()
        end)
        script.actions.play.on_released(function(key)
            down = false
            script.redraw()
        end)
        script.actions.shift.on_pressed(function() keyboard.hold(keyboard.keys.LeftShift) end)
    "##;

    fn on(slot: usize) -> NamedKey {
        let id = KeyId::at(slot, Variant::Ansi).unwrap();
        NamedKey { id, label: id.to_string() }
    }

    fn shown(slot: usize, id: &str, color: &str) -> ShownKey {
        let options = serde_json::json!({ "color": color }).as_object().unwrap().clone();
        ShownKey { slot, on: on(slot), id: id.into(), options: Arc::new(options), set_options: Arc::default(), size: (10, 4) }
    }

    fn red_columns(pixmap: &Pixmap) -> usize {
        (0..pixmap.width()).filter(|&x| pixmap.pixel(x, 0).is_some_and(|p| p.red() == 255 && p.alpha() == 255)).count()
    }

    #[test]
    fn config_luau_declares_the_actions() {
        let (_scratch, installed) = key_set("declares", CONFIG, PLAY);
        let declared = declare(&installed.package).unwrap();
        assert_eq!(declared["play"], DeclaredKey::Action { title: "Play".into(), prevents_default: true });
        assert!(!declared["shift"].prevents_default());
    }

    #[test]
    fn a_shown_key_draws_hears_presses_and_sends() {
        let (_scratch, installed) = key_set("shown", CONFIG, PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed, None);
        set.show(vec![shown(7, "play", "#ff0000")]);
        let drawn = set.draw(font);
        assert_eq!(drawn.len(), 1);
        assert_eq!((drawn[0].0.slot, red_columns(&drawn[0].1)), (7, 5));
        assert!(set.draw(font).is_empty(), "nothing asked for a redraw");

        set.press(7, true);
        set.press(3, true);
        assert_eq!(red_columns(&set.draw(font)[0].1), 10);
        let play = SendUsage::Consumer(0xcd);
        assert_eq!(set.take_sends(), [KeySend { usage: play, down: true }, KeySend { usage: play, down: false }]);
        set.press(7, false);
        assert_eq!(red_columns(&set.draw(font)[0].1), 5, "on_released's script.redraw redrew it");
        assert_eq!(set.error(), None);
    }

    fn started(name: &str, config: &str, script: &str) -> (Scratch, KeySet) {
        let (scratch, installed) = key_set(name, config, script);
        (scratch, KeySet::start(installed, None))
    }

    #[test]
    fn a_set_declares_actions_and_the_old_names_say_what_to_write() {
        let handled = "script.actions.go.on_pressed(function() keyboard.send(keyboard.keys.F13) end)";
        let (_scratch, set) = started("actions", "action('go', 'Go')", handled);
        assert_eq!(set.error(), None);
        for (config, script, says) in [
            ("key('go', 'Go')", handled, "key(...) is now action(...)"),
            ("action('go', 'Go')", "script.keys.go.on_pressed(function() end)", "script.keys is now script.actions"),
            ("action('go', 'Go')", "for id, key in script.keys do end", "script.keys is now script.actions"),
            ("action('go', 'Go')", "for id, key in pairs(script.keys) do end", "script.keys is now script.actions"),
            ("action('go', 'Go')", "script.on_nothing(function() end)", "on_nothing isn't an event this script has"),
            ("action('go', 'Go')", "script.send('KC_F13')", "script.send is now keyboard.send"),
            ("action('go', 'Go')", "script.hold('KC_F13')", "script.hold is now keyboard.hold"),
            ("action('go', 'Go')", "script.release('KC_F13')", "script.release is now keyboard.release"),
        ] {
            let (_scratch, set) = started("old-names", config, script);
            assert!(set.error().is_some_and(|e| e.contains(says)), "{config} {script}: {:?}", set.error());
        }
    }

    #[test]
    fn an_action_sends_holds_and_releases_keys_by_their_id() {
        let script = "
            script.actions.go.on_pressed(function(key) keyboard.send(keyboard.keys.F13) keyboard.hold(keyboard.keys.LeftCtrl) keyboard.send(key.id) end)
            script.actions.go.on_released(function() keyboard.release(keyboard.keys.LeftCtrl) end)
        ";
        let (_scratch, mut set) = started("sends", "action('go', 'Go')", script);
        set.show(vec![shown(7, "go", "#ff0000")]);
        let (f13, ctrl, f7) = (SendUsage::Key(0x68), SendUsage::Key(0xe0), SendUsage::Key(0x40));
        set.press(7, true);
        let tap = |usage| [KeySend { usage, down: true }, KeySend { usage, down: false }];
        assert_eq!(set.take_sends(), [&tap(f13)[..], &[KeySend { usage: ctrl, down: true }], &tap(f7)].concat());
        set.press(7, false);
        assert_eq!(set.take_sends(), [KeySend { usage: ctrl, down: false }]);
        for (id, says) in [("LeftFn", "LeftFn can't be sent"), ("KC_F7", "KC_F7 isn't a key id: write F7"), ("PlayPuase", "PlayPuase isn't a key id")] {
            let (_scratch, set) = started("refused", "action('go', 'Go')", &format!("keyboard.send('{id}')"));
            assert!(set.error().is_some_and(|e| e.contains(says)), "{id}: {:?}", set.error());
        }
    }

    #[test]
    fn every_sendable_id_sends_what_its_old_code_did() {
        use glassdeck_layout::keymap::{KeyAction, Keymap};
        let mut old: BTreeMap<String, String> = BTreeMap::new();
        for variant in [Variant::Ansi, Variant::Iso] {
            for (position, action) in Keymap::default_for(variant).base().iter().enumerate() {
                if let KeyAction::Key { code, .. } = action {
                    old.insert(KeyId::at(position, variant).unwrap().to_string(), code.clone());
                }
            }
        }
        let only_sent = [
            ("PlayPause", "KC_MEDIA_PLAY_PAUSE"),
            ("NextTrack", "KC_MEDIA_NEXT_TRACK"),
            ("PreviousTrack", "KC_MEDIA_PREV_TRACK"),
            ("Stop", "KC_MEDIA_STOP"),
            ("Mute", "KC_AUDIO_MUTE"),
            ("VolumeUp", "KC_AUDIO_VOL_UP"),
            ("VolumeDown", "KC_AUDIO_VOL_DOWN"),
            ("BrightnessUp", "KC_BRIGHTNESS_UP"),
            ("BrightnessDown", "KC_BRIGHTNESS_DOWN"),
            ("Sleep", "KC_SYSTEM_SLEEP"),
            ("RightWin", "KC_RIGHT_GUI"),
            ("Menu", "KC_APPLICATION"),
            ("NumLock", "KC_NUM_LOCK"),
            ("ScrollLock", "KC_SCROLL_LOCK"),
            ("NonUsHash", "KC_NONUS_HASH"),
        ];
        old.extend(only_sent.map(|(id, code)| (id.to_owned(), code.to_owned())));
        old.extend((13..=24).map(|n| (format!("F{n}"), format!("KC_F{n}"))));
        let sendable = KeyId::all().filter(|key| key.sends().is_some()).map(|key| key.to_string()).collect::<Vec<_>>();
        assert_eq!(old.keys().collect::<BTreeSet<_>>(), sendable.iter().collect(), "an id without its old code here");
        let script: String = old.keys().map(|id| format!("keyboard.send(keyboard.keys.{id})\n")).collect();
        let (_scratch, mut set) = started("every-id", "action('go', 'Go')", &script);
        let sent: Vec<SendUsage> = set.take_sends().iter().step_by(2).map(|send| send.usage).collect();
        assert_eq!(set.error(), None);
        for ((id, code), usage) in old.iter().zip(sent) {
            assert_eq!(Some(usage), glassdeck_layout::usage::send_usage(code), "{id}");
        }
    }

    #[test]
    fn one_action_on_two_keys_knows_which_it_is_on() {
        let script = "script.actions.go.on_pressed(function(key) keyboard.send(key.id) end)";
        let (_scratch, mut set) = started("two-keys", "action('go', 'Go')", script);
        set.show(vec![shown(7, "go", "#ff0000"), shown(8, "go", "#ff0000")]);
        for (slot, usage) in [(7, 0x40), (8, 0x41)] {
            set.press(slot, true);
            assert_eq!(set.take_sends()[0].usage, SendUsage::Key(usage));
        }
    }

    #[test]
    fn a_new_label_draws_the_key_again_without_starting_it_over() {
        let script = "
            local pressed = 0
            script.actions.go.on_pressed(function() pressed += 1 end)
            script.actions.go.on_draw(function(key, ui) print(key.id, key.label, pressed) end)
        ";
        let (_scratch, mut set) = started("label", "action('go', 'Go')", script);
        let labelled = |label: &str| ShownKey { on: NamedKey { label: label.into(), ..on(7) }, ..shown(7, "go", "#ff0000") };
        let font = crate::built_in_font();
        set.show(vec![labelled("F7")]);
        assert_eq!(set.draw(font).len(), 1);
        set.press(7, true);
        set.show(vec![labelled("F7")]);
        assert!(set.draw(font).is_empty(), "nothing changed");
        set.show(vec![labelled("Prev")]);
        assert_eq!(set.draw(font).len(), 1);
        assert_eq!(set.error(), None);
        assert!(shown(7, "go", "#ff0000").goes_on_as(&labelled("Prev")) && !shown(7, "go", "#ff0000").goes_on_as(&shown(8, "go", "#ff0000")));
    }

    #[test]
    fn set_options_reach_on_options_and_key_options_default() {
        let (_scratch, installed) = key_set("options", CONFIG, PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed, None);
        let set_options = serde_json::json!({ "pressed_width": 3 }).as_object().unwrap().clone();
        set.show(vec![ShownKey { slot: 1, on: on(1), id: "play".into(), options: Arc::default(), set_options: Arc::new(set_options), size: (10, 4) }]);
        set.press(1, true);
        assert_eq!(red_columns(&set.draw(font)[0].1), 3, "the set's options, and the key's default colour");
    }

    #[test]
    fn a_key_shown_differently_starts_again_and_unloading_lets_go() {
        let (_scratch, installed) = key_set("again", CONFIG, PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed, None);
        set.show(vec![shown(7, "play", "#ff0000"), shown(8, "shift", "#ff0000")]);
        set.draw(font);
        set.show(vec![shown(7, "play", "#00ff00"), shown(8, "shift", "#ff0000")]);
        let drawn = set.draw(font);
        assert_eq!((drawn.len(), red_columns(&drawn[0].1)), (1, 0), "only the changed key draws again, green now");

        set.press(8, true);
        let shift = SendUsage::Key(0xe1);
        assert_eq!(set.take_sends(), [KeySend { usage: shift, down: true }]);
        assert_eq!(set.unload(), [KeySend { usage: shift, down: false }], "unloading let go of what it held");
    }

    #[test]
    fn a_failing_key_stops_its_set() {
        let (_scratch, installed) = key_set("fails", "action('bad', 'Bad')", "script.actions.bad.on_draw(function() error('no') end)");
        let mut set = KeySet::start(installed, None);
        set.show(vec![shown(1, "bad", "#ff0000")]);
        set.draw(crate::built_in_font());
        assert!(set.error().is_some_and(|e| e.contains("in bad's on_draw")));
        let (_scratch, installed) = key_set("unknown", CONFIG, PLAY);
        let mut unknown = KeySet::start(installed, None);
        unknown.show(vec![shown(1, "rewind", "#ff0000")]);
        assert!(unknown.error().is_some_and(|e| e.contains("no action or visual rewind")));
        let (_scratch, installed) = key_set("undeclared", CONFIG, "script.actions.rewind.on_draw(function() end)");
        assert!(KeySet::start(installed, None).error().is_some_and(|e| e.contains("script.actions.rewind isn't an action config.luau declares with action(...) (it declares: play, shift)")));
    }

    const WHITE_SQUARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="#fff"/></svg>"##;

    #[test]
    fn a_designed_key_draws_its_look_tinted() {
        let designed = r##"[{ "id": "replay", "title": "Replay", "look": "icons/replay.svg", "tint": "#ff0000ff" }]"##;
        let (_scratch, installed) = designed_set("designed", None, "-- only designed keys", designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        let declared = declare(&installed.package).unwrap();
        assert_eq!(declared["replay"], DeclaredKey::Visual { title: "Replay".into() });

        let mut set = KeySet::start(installed, None);
        set.show(vec![ShownKey { slot: 2, on: on(2), id: "replay".into(), options: Arc::default(), set_options: Arc::default(), size: (8, 8) }]);
        let drawn = set.draw(crate::built_in_font());
        assert_eq!(set.error(), None);
        let middle = drawn[0].1.pixel(4, 4).unwrap();
        assert_eq!((middle.red(), middle.green(), middle.blue(), middle.alpha()), (255, 0, 0, 255), "the icon, tinted red");
        assert_eq!(drawn[0].1.pixel(0, 0).unwrap().alpha(), 0, "an icon takes half the key, centred");
    }

    #[test]
    fn a_key_drawn_alone_can_be_pressed() {
        let (_scratch, installed) = key_set("alone", CONFIG, PLAY);
        let font = crate::built_in_font();
        let up = KeySet::draw_alone(installed.clone(), shown(0, "play", "#ff0000"), false, font).unwrap();
        let down = KeySet::draw_alone(installed, shown(0, "play", "#ff0000"), true, font).unwrap();
        assert_eq!((red_columns(&up), red_columns(&down)), (5, 10));
    }

    #[test]
    fn each_key_of_a_set_draws_by_its_name() {
        let designed = r##"[{ "id": "replay", "title": "Replay", "look": "icons/replay.svg" }]"##;
        let (_scratch, installed) = designed_set("each", Some(CONFIG), PLAY, designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        let keys = vec![shown(0, "play", "#ff0000"), ShownKey { slot: 1, on: on(1), id: "replay".into(), options: Arc::default(), set_options: Arc::default(), size: (8, 8) }];
        let mut drawn = KeySet::draw_each(installed, keys, crate::built_in_font()).unwrap();
        drawn.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(drawn.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["play", "replay"]);
        assert_eq!(red_columns(&drawn[0].1), 5);
    }

    #[test]
    fn a_designed_key_needs_its_look_and_an_id_of_its_own() {
        let designed = r#"[{ "id": "gone", "title": "Gone", "look": "icons/gone.svg" }]"#;
        let (_scratch, installed) = designed_set("lookless", None, "-- only designed keys", designed, &[]);
        assert!(KeySet::start(installed, None).error().is_some_and(|e| e.contains("isn't one of its resources")));
        let designed = r#"[{ "id": "play", "title": "Play", "look": "icons/replay.svg" }]"#;
        let (_scratch, installed) = designed_set("clash", Some(CONFIG), PLAY, designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        assert!(format!("{:#}", declare(&installed.package).unwrap_err()).contains("has the id of an action config.luau declares"));
    }

    #[test]
    fn a_set_that_breaks_lets_go_of_the_keys_it_held() {
        let script = r#"
            script.actions.play.on_pressed(function() keyboard.hold(keyboard.keys.LeftShift) end)
            script.actions.play.on_released(function() error("broke") end)
        "#;
        let (_scratch, installed) = key_set("breaks-holding", CONFIG, script);
        let mut set = KeySet::start(installed, None);
        set.show(vec![shown(0, "play", "#ff0000")]);
        set.press(0, true);
        assert_eq!(set.take_sends().iter().map(|send| send.down).collect::<Vec<_>>(), [true]);
        set.press(0, false);
        assert!(set.error().is_some_and(|e| e.contains("broke")));
        assert_eq!(set.take_sends().iter().map(|send| send.down).collect::<Vec<_>>(), [false]);
        assert_eq!(set.take_sends(), []);
    }
}
