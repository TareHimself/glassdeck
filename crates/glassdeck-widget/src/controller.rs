//! A controller: one package's `keyboard.luau`, which turns the theme's Controlled key layers on and off
//! through `layers.controlled`, by the names you gave them. It hears its `host.luau` on `bridge`, and
//! can't send it anything.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result};
use glassdeck_luau::keyboard::{KeyboardStart, KeyboardVm, start_keyboard};
use glassdeck_luau::messages::{ScriptMessages, Sending};
use glassdeck_luau::{LuaResultExt, PackageResources, Print, ScriptError, Vm};
use glassdeck_package::ResourceKind;
use mlua::{Lua, MetaMethod, UserData, UserDataFields, UserDataMethods};

use crate::Installed;
use crate::run::{PackageScript, ScriptRun};

/// Which names the theme's Controlled layers have, and which of them the script turned on.
#[derive(Debug, Default)]
struct Switches {
    names: BTreeSet<String>,
    on: BTreeSet<String>,
}

type Shared = Rc<RefCell<Switches>>;

pub struct Controller {
    installed: Installed,
    run: ScriptRun<Live>,
    /// The names that were on at the last `take_on`
    taken: BTreeSet<String>,
}

impl PackageScript for Controller {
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

/// Field order matters: the Lua values drop before the VM that owns them.
struct Live {
    switches: Shared,
    messages: ScriptMessages,
    vm: Vm,
}

impl Controller {
    /// Never fails: a controller whose script can't start turns nothing on and logs why.
    /// `print` takes what the script prints, instead of the process's own output.
    pub fn start(installed: Installed, names: BTreeSet<String>, print: Option<Print>) -> Self {
        let run = ScriptRun::start(label(&installed), || Live::start(&installed, names, print));
        Self { installed, run, taken: BTreeSet::new() }
    }

    /// One that isn't run, because its package is blocked.
    pub fn blocked(installed: Installed, error: &str) -> Self {
        Self { run: ScriptRun::blocked(label(&installed), error), installed, taken: BTreeSet::new() }
    }

    /// The theme's Controlled layers are now called `names`. A name that's gone stays on, harmlessly,
    /// until the script turns it off.
    pub fn rename(&mut self, names: BTreeSet<String>) {
        if let Some(live) = self.run.running() {
            live.switches.borrow_mut().names = names;
        }
    }

    pub fn deliver_message(&mut self, message: u16, payload: &[u8]) {
        self.run.with(|live| live.messages.deliver(&live.vm, message, payload));
    }

    pub fn tick(&mut self, now: Instant) {
        self.run.with(|live| live.vm.run_due_timers(now));
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.run.running()?.vm.next_timer()
    }

    /// The names turned on, if they changed since the last call. A controller that stopped has none on.
    pub fn take_on(&mut self) -> Option<BTreeSet<String>> {
        let on = self.run.running().map(|live| live.switches.borrow().on.clone()).unwrap_or_default();
        (on != self.taken).then(|| {
            self.taken.clone_from(&on);
            on
        })
    }
}

fn label(installed: &Installed) -> String {
    format!("controller {}", installed.package.id())
}

impl Live {
    fn start(installed: &Installed, names: BTreeSet<String>, print: Option<Print>) -> Result<Self> {
        let package = &installed.package;
        let source = package.keyboard_script()?.with_context(|| format!("{} has no keyboard.luau", package.id()))?;
        let bridge = package.bridge_script()?;
        let switches: Shared = Rc::new(RefCell::new(Switches { names, ..Switches::default() }));
        let start = KeyboardStart { source: &source, bridge: bridge.as_deref(), sending: Sending::Nothing, print, live: false };
        let KeyboardVm { messages, vm, .. } = start_keyboard(start, &[], |vm, api| {
            let lua = vm.lua();
            lua.globals().set("layers", layers_api(lua, &switches)?).lua_context("installing layers")?;
            vm.install_resources(api, ResourceKind::Keyboard, &[], &PackageResources::of(package))
        })?;
        Ok(Self { switches, messages, vm })
    }
}

/// `layers.controlled`, whose fields are the theme's Controlled layers by name.
fn layers_api(lua: &Lua, switches: &Shared) -> Result<mlua::Table> {
    let layers = lua.create_table().lua_context("creating layers")?;
    layers.raw_set("controlled", Controlled(Rc::clone(switches))).lua_context("installing layers.controlled")?;
    Ok(layers)
}

struct Controlled(Shared);

impl UserData for Controlled {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |_, this, name: String| {
            known(&this.0.borrow(), &name)?;
            Ok(ControlledLayer { name, switches: Rc::clone(&this.0) })
        });
    }
}

/// One name's Controlled layers, as `layers.controlled.<name>`.
struct ControlledLayer {
    name: String,
    switches: Shared,
}

impl UserData for ControlledLayer {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("active", |_, this| Ok(this.switches.borrow().on.contains(&this.name)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("set_active", |_, this, on: bool| {
            let mut switches = this.switches.borrow_mut();
            known(&switches, &this.name)?;
            if on {
                switches.on.insert(this.name.clone());
            } else {
                switches.on.remove(&this.name);
            }
            Ok(())
        });
    }
}

fn known(switches: &Switches, name: &str) -> mlua::Result<()> {
    if switches.names.contains(name) {
        return Ok(());
    }
    let names = if switches.names.is_empty() { "none".to_owned() } else { switches.names.iter().cloned().collect::<Vec<_>>().join(", ") };
    Err(mlua::Error::runtime(format!("the theme has no Controlled layer called {name:?}; it has {names}")))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::SystemTime;

    use glassdeck_package::{Board, NothingToCompile, BoardPictures};

    use super::*;

    fn installed(folder: &Path, keyboard: &str, bridge: &str) -> Installed {
        let _ = fs::remove_dir_all(folder);
        let source = folder.join("source");
        fs::create_dir_all(&source).unwrap();
        let manifest = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.keys", "title": "Keys", "version": "1.0.0", "type": "controller", "details": { "format": 1 } }"#;
        fs::write(source.join("manifest.json"), manifest).unwrap();
        fs::write(source.join("keyboard.luau"), keyboard).unwrap();
        fs::write(source.join("bridge.luau"), bridge).unwrap();
        let deck = glassdeck_package::pack_folder(&source, &folder.join("keys.deck")).unwrap();
        let board = folder.join(Board::file_name(deck.id()));
        deck.write_board(&board, NothingToCompile, BoardPictures::AsTheyAre).unwrap();
        Installed { package: Rc::new(Board::open(&board).unwrap()), modified: SystemTime::now() }
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_bridge_message_turns_a_controlled_layer_on_by_name() {
        let folder = std::env::temp_dir().join(format!("glassdeck-controller-{}", std::process::id()));
        let script = r#"
            bridge.on_focus(function(app)
                layers.controlled.Music:set_active(app == "Spotify")
                assert(layers.controlled.Music.active == (app == "Spotify"))
            end)
        "#;
        let bridge = "export type focus = KeyboardState<string>";
        let mut controller = Controller::start(installed(&folder, script, bridge), names(&["Music", "Game"]), None);
        assert_eq!(controller.error(), None);
        assert_eq!(controller.take_on(), None, "nothing is on before the host says");

        let spotify = glassdeck_messages::encode(&glassdeck_messages::parse(bridge).unwrap().0[0].shape, &glassdeck_messages::Value::String("Spotify".into()));
        controller.deliver_message(0, &spotify);
        assert_eq!(controller.take_on(), Some(names(&["Music"])));
        controller.deliver_message(0, &spotify);
        assert_eq!(controller.take_on(), None, "already on");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_name_the_theme_lacks_stops_the_controller_and_says_which_it_has() {
        let folder = std::env::temp_dir().join(format!("glassdeck-controller-missing-{}", std::process::id()));
        let controller = Controller::start(installed(&folder, "layers.controlled.Games:set_active(true)", ""), names(&["Music"]), None);
        let error = controller.error().unwrap();
        assert!(error.message.contains(r#"no Controlled layer called "Games"; it has Music"#), "{error}");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_controller_that_breaks_turns_its_layers_off() {
        let folder = std::env::temp_dir().join(format!("glassdeck-controller-breaks-{}", std::process::id()));
        let script = r#"
            layers.controlled.Music:set_active(true)
            bridge.on_focus(function(app) error("broke") end)
        "#;
        let bridge = "export type focus = KeyboardState<string>";
        let mut controller = Controller::start(installed(&folder, script, bridge), names(&["Music"]), None);
        assert_eq!(controller.take_on(), Some(names(&["Music"])));
        assert_eq!(controller.take_on(), None);

        let shape = &glassdeck_messages::parse(bridge).unwrap().0[0].shape;
        controller.deliver_message(0, &glassdeck_messages::encode(shape, &glassdeck_messages::Value::String("Steam".into())));
        assert!(controller.error().is_some_and(|e| e.message.contains("broke")));
        assert_eq!(controller.take_on(), Some(names(&[])));
        fs::remove_dir_all(&folder).unwrap();
    }
}
