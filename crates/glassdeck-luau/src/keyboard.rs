//! What every `keyboard.luau` gets, and the keys that key effects and backgrounds add.

use anyhow::{Context, Result};
pub use glassdeck_layout::key_id::KeyId;
use glassdeck_layout::{KEY_RADIUS, Layout, Rect, Variant};
use glassdeck_messages::Half;
use glassdeck_package::KEYBOARD_SCRIPT;
use mlua::{Lua, Table, Vector};

use crate::events::{Event, install_events};
use crate::messages::{ScriptMessages, Sending, read_messages};
use crate::{LuaResultExt, Print, Vm, install_shared, strict, system_api};

/// A `keyboard.luau` to start, and what it may do.
pub struct KeyboardStart<'a> {
    pub source: &'a str,
    /// Its package's `bridge.luau`
    pub bridge: Option<&'a str>,
    pub sending: Sending,
    /// Where its `print` goes, instead of the process's own output
    pub print: Option<Print>,
    /// Whether it has `live` resources, as widgets do
    pub live: bool,
}

/// A `keyboard.luau` that has run. Field order matters: the Lua values drop before the VM that owns them.
pub struct KeyboardVm<T> {
    /// What the caller's `install` gave back
    pub installed: T,
    pub messages: ScriptMessages,
    pub vm: Vm,
}

/// Starts a `keyboard.luau` as every one starts: its globals, a `script` table with `events`, `keyboard`
/// with the keys' ids, whatever `install` adds to those, its `bridge`, then its first run.
pub fn start_keyboard<T>(start: KeyboardStart, events: &[&Event], install: impl FnOnce(&Vm, &Table) -> Result<T>) -> Result<KeyboardVm<T>> {
    let vm = Vm::new()?;
    if let Some(print) = start.print {
        vm.install_print(print)?;
    }
    if start.live {
        vm.install_live_resources()?;
    }
    install_keyboard_globals(&vm)?;
    vm.seal()?;
    let script = keyboard_script(&vm)?;
    install_events(vm.lua(), &script, events)?;
    vm.lua().globals().set("keyboard", keyboard_table(vm.lua())?).lua_context("injecting keyboard")?;
    let installed = install(&vm, &script)?;
    vm.lua().globals().set("script", script).lua_context("injecting script")?;
    let messages = ScriptMessages::install(vm.lua(), read_messages(start.bridge)?, Half::Keyboard, start.sending)?;
    vm.load::<()>(start.source, KEYBOARD_SCRIPT)?;
    Ok(KeyboardVm { installed, messages, vm })
}

/// `keyboard`, with every key's id in `keyboard.keys`.
fn keyboard_table(lua: &Lua) -> Result<Table> {
    let keys = lua.create_table().lua_context("creating keyboard.keys")?;
    for key in KeyId::all() {
        keys.raw_set(key.as_str(), key.as_str()).lua_context("filling keyboard.keys")?;
    }
    strict(lua, &keys, Vec::new(), |name, _| match KeyId::parse(name) {
        Ok(key) => format!("keyboard.keys.{key} is missing"),
        Err(why) => format!("keyboard.keys.{name}: {why}"),
    })?;
    keys.set_readonly(true);
    let keyboard = lua.create_table().lua_context("creating keyboard")?;
    keyboard.raw_set("keys", keys).lua_context("creating keyboard")?;
    Ok(keyboard)
}

/// `key-ids.d.luau`: the ids as types, which `keyboard.keys` and a key's `id` have.
pub fn key_id_definitions() -> String {
    let union = |keys: &mut dyn Iterator<Item = KeyId>| keys.map(|key| format!("\"{key}\"")).collect::<Vec<_>>().join(" | ");
    let names: Vec<String> = KeyId::all().map(|key| format!("{key}: \"{key}\"")).collect();
    format!(
        "-- Every key's id, by its name.\nexport type KeyIds = {{ {} }}\n\n\
         -- The ids of the keys on the keyboard.\nexport type BoardKey = {}\n\n\
         -- The ids that can be sent, which are all but Fn's.\nexport type SendKey = {}\n",
        names.join(", "),
        union(&mut KeyId::all().filter(|key| key.is_on_a_board())),
        union(&mut KeyId::all().filter(|key| key.sends().is_some())),
    )
}

/// `color`, `format`, `ease`, `locale`, `system` and `drift`, which every `keyboard.luau` has. Before `seal`.
fn install_keyboard_globals(vm: &Vm) -> Result<()> {
    let lua = vm.lua();
    install_shared(lua)?;
    let globals = lua.globals();
    globals.set("system", system_api(lua)?).lua_context("installing system")?;
    let drift_of = lua.create_function(|_, (t, centre, amount, speed, phase): (f32, Vector, Vector, Vector, Option<Vector>)| {
        Ok(drift(t, centre, amount, speed, phase.unwrap_or_default()))
    });
    globals.set("drift", drift_of.lua_context("creating drift")?).lua_context("installing drift")?;
    Ok(())
}

/// The `script` table every `keyboard.luau` starts from, with `script.every`.
fn keyboard_script(vm: &Vm) -> Result<Table> {
    let script = vm.lua().create_table().lua_context("creating script")?;
    script.raw_set("every", vm.every_function()?).lua_context("creating script.every")?;
    Ok(script)
}

/// Wanders around `centre` by up to `amount`: x follows `sin(t * speed.x + phase.x)`, y `cos(t * speed.y + phase.y)`.
pub fn drift(t: f32, centre: Vector, amount: Vector, speed: Vector, phase: Vector) -> Vector {
    let x = centre.x() + amount.x() * (t * speed.x() + phase.x()).sin();
    let y = centre.y() + amount.y() * (t * speed.y() + phase.y()).cos();
    Vector::new(x, y, 0.0, 0.0)
}

/// `script.keys` and `script.on_key`.
pub struct Keys {
    on_key: Event,
    list: Table,
    layout: Variant,
}

impl Keys {
    /// The event for `script.on_key`, to install with the area's own events, as a script's events are
    /// installed together.
    pub fn event() -> Event {
        Event::new("key")
    }

    /// Fills in `script.keys` for `layout`, in panel pixels. `on_key` came from `Keys::event`.
    pub fn install(lua: &Lua, script: &Table, layout: Variant, on_key: Event) -> Result<Self> {
        let list = lua.create_table().lua_context("creating script.keys")?;
        for (index, &key) in Layout::new(layout).keys.iter().enumerate() {
            list.raw_set(index + 1, key_table(lua, layout, index, key)?).lua_context("filling script.keys")?;
        }
        script.raw_set("keys", &list).lua_context("installing script.keys")?;
        Ok(Self { on_key, list, layout })
    }

    /// The board `script.keys` was filled in for.
    pub fn layout(&self) -> Variant {
        self.layout
    }

    /// Key `key`, counting from 0 in the layout's order, went down or came up: to `script.on_key`, with
    /// the key's table from `script.keys`, if the script registered one.
    pub fn deliver(&self, vm: &Vm, key: u16, down: bool) -> Result<()> {
        let Some(callback) = self.on_key.callback() else { return Ok(()) };
        let table: Table = self.list.raw_get(usize::from(key) + 1).lua_context(&format!("the layout has no key {key}"))?;
        vm.run(&callback, (table, down)).context("in script.on_key")
    }
}

/// The key of `layout` that is `index`th from 0, as scripts see it, counting from 1 as Lua does.
pub fn key_table(lua: &Lua, layout: Variant, index: usize, Rect { x, y, width, height }: Rect) -> Result<Table> {
    let key = lua.create_table().lua_context("creating a key")?;
    let id = KeyId::at(index, layout).with_context(|| format!("the layout has no key {index}"))?;
    key.raw_set("index", index + 1).lua_context("filling a key")?;
    key.raw_set("id", id.as_str()).lua_context("filling a key")?;
    key.raw_set("center", Vector::new(x + width / 2.0, y + height / 2.0, 0.0, 0.0)).lua_context("filling a key")?;
    key.raw_set("size", Vector::new(width, height, 0.0, 0.0)).lua_context("filling a key")?;
    key.raw_set("radius", KEY_RADIUS).lua_context("filling a key")?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::install_events;

    #[test]
    fn on_key_gets_the_same_table_as_script_keys_in_panel_pixels() {
        let vm = Vm::new().unwrap();
        install_keyboard_globals(&vm).unwrap();
        let script = keyboard_script(&vm).unwrap();
        let on_key = Keys::event();
        install_events(vm.lua(), &script, &[&on_key]).unwrap();
        let keys = Keys::install(vm.lua(), &script, Variant::Ansi, on_key).unwrap();
        vm.lua().globals().set("script", script).unwrap();
        vm.load::<()>("script.on_key(function(key, down) same = key == script.keys[key.index] heard = { key.index, down, key.center.x } end)", "keyboard.luau").unwrap();
        keys.deliver(&vm, 0, true).unwrap();
        let first = Layout::new(Variant::Ansi).keys[0];
        let heard: (usize, bool, f32) = vm.lua().load("return heard[1], heard[2], heard[3]").eval().unwrap();
        assert_eq!(heard, (1, true, first.x + first.width / 2.0));
        assert!(vm.lua().globals().get::<bool>("same").unwrap());
        assert!(keys.deliver(&vm, 999, false).is_err(), "a key the layout doesn't have");
    }

    #[test]
    fn every_keyboard_script_has_system_drift_and_timers() {
        let source = "script.every(1, function() end) at = drift(0, vector.zero, vector.one, vector.one) cores = system.cpu().cores";
        let start = KeyboardStart { source, bridge: None, sending: Sending::Nothing, print: None, live: false };
        let KeyboardVm { vm, .. } = start_keyboard(start, &[], |_, _| Ok(())).unwrap();
        assert!(vm.next_timer().is_some());
        let at: Vector = vm.lua().globals().get("at").unwrap();
        assert_eq!((at.x(), at.y()), (0.0, 1.0));
    }

    #[test]
    fn a_keyboard_script_has_its_events_and_what_its_caller_installs() {
        let draw = Event::new("draw");
        let start = KeyboardStart { source: "script.on_draw(function() end) script.ready = script.extra", bridge: None, sending: Sending::Nothing, print: None, live: false };
        let started = start_keyboard(start, &[&draw], |vm, script| script.raw_set("extra", true).lua_context("test").map(|()| vm.used_memory())).unwrap();
        assert!(started.installed > 0);
        assert!(draw.callback().is_some());
        let with_live = |live| start_keyboard(KeyboardStart { source: "local photo = live.resource('photo')", bridge: None, sending: Sending::Nothing, print: None, live }, &[], |_, _| Ok(()));
        assert!(with_live(true).is_ok());
        let error = format!("{:#}", with_live(false).err().unwrap());
        assert!(error.contains("attempt to index nil with 'resource'"), "only widgets have live resources: {error}");
    }
}
