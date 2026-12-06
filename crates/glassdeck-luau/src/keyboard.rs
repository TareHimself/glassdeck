//! What every `keyboard.luau` gets, and the keys that key effects and backgrounds add.

use anyhow::{Context, Result};
use glassdeck_layout::{KEY_RADIUS, Layout, Rect, Variant};
use mlua::{Lua, Table, Vector};

use crate::events::Event;
use crate::{LuaResultExt, Vm, install_shared, system_api};

/// `color`, `format`, `ease`, `locale`, `system` and `drift`, which every `keyboard.luau` has. Before `seal`.
pub fn install_keyboard_globals(vm: &Vm) -> Result<()> {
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
pub fn keyboard_script(vm: &Vm) -> Result<Table> {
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
            list.raw_set(index + 1, key_table(lua, index, key)?).lua_context("filling script.keys")?;
        }
        script.raw_set("keys", &list).lua_context("installing script.keys")?;
        Ok(Self { on_key, list })
    }

    /// Key `key`, counting from 0 in the layout's order, went down or came up: to `script.on_key`, with
    /// the key's table from `script.keys`, if the script registered one.
    pub fn deliver(&self, vm: &Vm, key: u16, down: bool) -> Result<()> {
        let Some(callback) = self.on_key.callback() else { return Ok(()) };
        let table: Table = self.list.raw_get(usize::from(key) + 1).lua_context(&format!("the layout has no key {key}"))?;
        vm.run(&callback, (table, down)).context("in script.on_key")
    }
}

/// A key as scripts see it, counting from 1 as Lua does.
pub fn key_table(lua: &Lua, index: usize, Rect { x, y, width, height }: Rect) -> Result<Table> {
    let key = lua.create_table().lua_context("creating a key")?;
    key.raw_set("index", index + 1).lua_context("filling a key")?;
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
        let vm = Vm::new().unwrap();
        install_keyboard_globals(&vm).unwrap();
        vm.lua().globals().set("script", keyboard_script(&vm).unwrap()).unwrap();
        vm.load::<()>("script.every(1, function() end) at = drift(0, vector.zero, vector.one, vector.one) cores = system.cpu().cores", "keyboard.luau").unwrap();
        assert!(vm.next_timer().is_some());
        let at: Vector = vm.lua().globals().get("at").unwrap();
        assert_eq!((at.x(), at.y()), (0.0, 1.0));
    }
}
