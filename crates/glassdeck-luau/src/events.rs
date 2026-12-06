//! `script.on_<event>(fn)`: what a script does when something happens to it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use anyhow::{Context, Result, bail};
use mlua::{Function, Lua, Table, Value};

use crate::{LuaResultExt, ON_PREFIX, Vm, decode, strict_prefix};

/// Something that can happen to a script, and the one function it registered for it.
#[derive(Clone)]
pub struct Event {
    name: &'static str,
    callback: Rc<RefCell<Option<Function>>>,
    called: Rc<Cell<bool>>,
}

impl Event {
    pub fn new(name: &'static str) -> Self {
        Self { name, callback: Rc::default(), called: Rc::default() }
    }

    pub fn callback(&self) -> Option<Function> {
        self.callback.borrow().clone()
    }

    fn register(&self, lua: &Lua) -> mlua::Result<Function> {
        let Self { name, callback, .. } = self.clone();
        lua.create_function(move |_, function: Function| {
            let mut callback = callback.borrow_mut();
            if callback.is_some() {
                return Err(mlua::Error::runtime(format!("script.on_{name} was already called; register one function")));
            }
            *callback = Some(function);
            Ok(())
        })
    }
}

/// Gives `script` its `on`, with these events. Any other is an error naming them.
pub fn install_events(lua: &Lua, script: &Table, events: &[&Event]) -> Result<()> {
    let names: Vec<String> = events.iter().map(|event| format!("{ON_PREFIX}{}", event.name)).collect();
    for (event, name) in events.iter().zip(&names) {
        let register = event.register(lua).lua_context(&format!("creating script.{name}"))?;
        script.raw_set(name.as_str(), register).lua_context(&format!("installing script.{name}"))?;
    }
    strict_prefix(lua, script, ON_PREFIX, names, |name, known| format!("{name} isn't an event this script has (it has: {known})"))
}

/// Gives the keyboard half's `script.on_options` its `{ options, changed }` from the host side
/// (MessagePack); whether the script registered a function to take them. The first call says every
/// option changed, so a script that restarts can be handed the latest options again.
pub fn deliver_options(vm: &Vm, options: &Event, payload: &[u8]) -> Result<bool> {
    let Some(callback) = options.callback() else { return Ok(false) };
    let Value::Table(sent) = decode(vm.lua(), payload)? else { bail!("the options sent aren't a table") };
    let values: Value = sent.raw_get("options").lua_context("reading the options sent")?;
    let changed: Table = sent.raw_get("changed").lua_context("reading the options sent")?;
    if !options.called.replace(true) {
        all_changed(&changed).lua_context("reading the options sent")?;
    }
    vm.run(&callback, (values, changed)).context("in script.on_options")?;
    Ok(true)
}

fn all_changed(changed: &Table) -> mlua::Result<()> {
    let entries: Vec<(Value, Value)> = changed.pairs().collect::<mlua::Result<_>>()?;
    for (key, value) in entries {
        match value {
            Value::Table(section) => all_changed(&section)?,
            _ => changed.raw_set(key, true)?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_event_takes_one_function_and_others_are_errors() {
        let vm = Vm::new().unwrap();
        let (draw, resize) = (Event::new("draw"), Event::new("resize"));
        let script = vm.lua().create_table().unwrap();
        install_events(vm.lua(), &script, &[&draw, &resize]).unwrap();
        vm.lua().globals().set("script", script).unwrap();

        vm.load::<()>("script.on_draw(function() end)", "test").unwrap();
        assert!(draw.callback().is_some());
        assert!(resize.callback().is_none());

        let error = |source: &str| format!("{:#}", vm.load::<()>(source, "test").unwrap_err());
        assert!(error("script.on_draw(function() end)").contains("script.on_draw was already called"));
        assert!(error("script.on_drew(function() end)").contains("on_drew isn't an event this script has (it has: on_draw, on_resize)"));
        assert!(vm.load::<()>("script.on_resize(3)", "test").is_err());
    }

    #[test]
    fn the_first_options_say_everything_changed() {
        let vm = Vm::new().unwrap();
        let options = Event::new("options");
        let script = vm.lua().create_table().unwrap();
        install_events(vm.lua(), &script, &[&options]).unwrap();
        vm.lua().globals().set("script", script).unwrap();
        vm.load::<()>("script.on_options(function(options, changed) heard = { options.speed, changed.speed, changed.look.hue } end)", "test").unwrap();
        let sent = |source: &str| crate::encode(vm.load::<Value>(source, "sent").unwrap()).unwrap();
        let heard = || {
            let heard: Table = vm.lua().globals().get("heard").unwrap();
            (heard.get::<f64>(1).unwrap(), heard.get::<bool>(2).unwrap(), heard.get::<bool>(3).unwrap())
        };
        let only_speed = sent("return { options = { speed = 2 }, changed = { speed = true, look = { hue = false } } }");
        let only_hue = sent("return { options = { speed = 2 }, changed = { speed = false, look = { hue = true } } }");

        assert!(deliver_options(&vm, &options, &only_hue).unwrap());
        assert_eq!(heard(), (2.0, true, true), "a restarted script hears it all");
        deliver_options(&vm, &options, &only_hue).unwrap();
        assert_eq!(heard(), (2.0, false, true));
        deliver_options(&vm, &options, &only_speed).unwrap();
        assert_eq!(heard(), (2.0, true, false));
    }
}
