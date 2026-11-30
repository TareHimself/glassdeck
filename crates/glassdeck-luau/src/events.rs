//! `script.on.<event>(fn)`: what a script does when something happens to it.

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Context, Result};
use mlua::{Function, Lua, Table};

use crate::{LuaResultExt, Vm, decode, strict};

/// Something that can happen to a script, and the one function it registered for it.
#[derive(Clone)]
pub struct Event {
    name: &'static str,
    callback: Rc<RefCell<Option<Function>>>,
}

impl Event {
    pub fn new(name: &'static str) -> Self {
        Self { name, callback: Rc::default() }
    }

    pub fn callback(&self) -> Option<Function> {
        self.callback.borrow().clone()
    }

    fn register(&self, lua: &Lua) -> mlua::Result<Function> {
        let Self { name, callback } = self.clone();
        lua.create_function(move |_, function: Function| {
            let mut callback = callback.borrow_mut();
            if callback.is_some() {
                return Err(mlua::Error::runtime(format!("script.on.{name} was already called; register one function")));
            }
            *callback = Some(function);
            Ok(())
        })
    }
}

/// Gives `script` its `on`, with these events. Any other is an error naming them.
pub fn install_events(lua: &Lua, script: &Table, events: &[&Event]) -> Result<()> {
    let on = lua.create_table().lua_context("creating script.on")?;
    for event in events {
        on.raw_set(event.name, event.register(lua).lua_context("creating script.on")?).lua_context("creating script.on")?;
    }
    strict(lua, &on, events.iter().map(|e| e.name.to_owned()).collect(), |name, known| {
        format!("{name} isn't something script.on has (it has: {known})")
    })?;
    script.raw_set("on", on).lua_context("installing script.on")
}

/// Gives the keyboard half's `script.on.options` the options from the implicit host (MessagePack);
/// whether the script registered a function to take them.
pub fn deliver_options(vm: &Vm, options: &Event, payload: &[u8]) -> Result<bool> {
    let Some(callback) = options.callback() else { return Ok(false) };
    let values = decode(vm.lua(), payload)?;
    vm.run(&callback, values).context("in script.on.options")?;
    Ok(true)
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

        vm.load::<()>("script.on.draw(function() end)", "test").unwrap();
        assert!(draw.callback().is_some());
        assert!(resize.callback().is_none());

        let error = |source: &str| format!("{:#}", vm.load::<()>(source, "test").unwrap_err());
        assert!(error("script.on.draw(function() end)").contains("script.on.draw was already called"));
        assert!(error("script.on.drew(function() end)").contains("drew isn't something script.on has (it has: draw, resize)"));
        assert!(vm.load::<()>("script.on.resize(3)", "test").is_err());
    }
}
