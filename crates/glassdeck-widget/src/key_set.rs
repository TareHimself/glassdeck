//! A key set: one package's `keyboard.luau` in its own VM. Its first run declares keys with
//! `script.key`; after that, each key a layer shows gets its own `Key` table and draws like a tiny widget.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use fontdue::Font;
use glassdeck_key_layers::Options;
use glassdeck_key_layers::doc::{DeclaredKey, DeclaredKeys};
use glassdeck_layout::usage::{SendUsage, send_usage};
use glassdeck_luau::json::json_to_value;
use glassdeck_luau::keyboard::{KeyboardStart, KeyboardVm, start_keyboard};
use glassdeck_luau::messages::Sending;
use glassdeck_luau::{LuaResultExt, PackageResources, ResourceRef, Vm};
use glassdeck_package::{Board, Format, Kind, Package, ResourceKind, SpriteFile, path_key};
use mlua::{Function, Lua, Table};
use resvg::tiny_skia::Pixmap;

use crate::Installed;
use crate::draw::{self, Measurer, ResourceCache};
use crate::instance::contained;
use crate::text::Scrolls;
use crate::ui::Ui;
use crate::vectors::vector;

/// One key a layer shows from this set, on one key slot.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownKey {
    pub slot: usize,
    pub key: String,
    pub options: Options,
    pub set_options: Options,
    pub size: (u32, u32),
}

/// A press or release a key set's script asked the PC to get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeySend {
    pub usage: SendUsage,
    pub down: bool,
}

/// The keys `package` declares, from its script's first run.
pub fn declare<F: Format>(package: &Rc<Package<F>>) -> Result<DeclaredKeys> {
    Ok(Live::start(package)?.declared())
}

pub struct KeySet {
    pub label: String,
    pub installed: Installed,
    run: Result<Box<Running>, String>,
}

struct Running {
    live: Live,
    shown: BTreeMap<usize, Shown>,
}

/// One shown key's own state. Field order matters: the Lua values drop before the VM does.
struct Shown {
    key: ShownKey,
    handlers: Rc<RefCell<Handlers>>,
    cleanup: Option<Function>,
    ui: Ui,
    images: ResourceCache,
    scrolls: Scrolls,
}

#[derive(Default)]
struct Handlers {
    draw: Option<Function>,
    press: Option<Function>,
}

struct Definition {
    title: String,
    prevents_default: bool,
    create: Function,
}

/// Field order matters: the Lua values drop before the VM that owns them.
struct Live {
    definitions: Rc<RefCell<BTreeMap<String, Definition>>>,
    sends: Rc<RefCell<Vec<KeySend>>>,
    held: Rc<RefCell<BTreeSet<SendUsageKey>>>,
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
    /// Never fails: a set whose script can't start shows nothing and logs why.
    pub fn start(installed: Installed) -> Self {
        let label = format!("key set {}", installed.package.id());
        let run = contained(|| Live::start(&installed.package)).map(|live| Box::new(Running { live, shown: BTreeMap::new() })).map_err(|e| {
            eprintln!("error: {label}: {e:#}");
            format!("{e:#}")
        });
        Self { label, installed, run }
    }

    pub fn error(&self) -> Option<&str> {
        self.run.as_ref().err().map(String::as_str)
    }

    /// Starts the keys newly shown and stops the ones no longer shown or shown differently.
    pub fn show(&mut self, keys: Vec<ShownKey>) {
        self.with_running(|running| running.show(keys));
    }

    pub fn press(&mut self, slot: usize, down: bool) {
        self.with_running(|running| running.press(slot, down));
    }

    pub fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) {
        self.with_running(|running| running.tick(now, frame_dt));
    }

    pub fn next_timer(&self) -> Option<Instant> {
        let running = self.run.as_ref().ok()?;
        running.live.vm.next_timer().into_iter().chain(running.shown.values().filter_map(|shown| shown.ui.redraw_at())).min()
    }

    /// One key's look, pressed or not, from a set started just for it.
    pub fn draw_alone(installed: Installed, key: ShownKey, pressed: bool, font: &Font) -> Result<Pixmap> {
        let mut set = Self::start(installed);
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
        let mut set = Self::start(installed);
        let names: BTreeMap<usize, String> = keys.iter().map(|k| (k.slot, k.key.clone())).collect();
        set.show(keys);
        let drawn = set.draw(font);
        if let Some(error) = set.error() {
            bail!("{error}");
        }
        Ok(drawn.into_iter().filter_map(|(shown, pixmap)| names.get(&shown.slot).map(|name| (name.clone(), pixmap))).collect())
    }

    pub fn wants_frame(&self) -> bool {
        self.run.as_ref().is_ok_and(|running| running.shown.values().any(|shown| shown.ui.wants_frame()))
    }

    /// The new look of each shown key that asked for a redraw, by slot.
    pub fn draw(&mut self, font: &Font) -> Vec<(ShownKey, Pixmap)> {
        let package = Rc::clone(&self.installed.package);
        let mut drawn = Vec::new();
        self.with_running(|running| {
            drawn = running.draw(&package, font)?;
            Ok(())
        });
        drawn
    }

    pub fn take_sends(&mut self) -> Vec<KeySend> {
        self.run.as_ref().map(|running| std::mem::take(&mut *running.live.sends.borrow_mut())).unwrap_or_default()
    }

    /// Stops every key, then lets go of whatever the script still holds.
    pub fn unload(mut self) -> Vec<KeySend> {
        self.show(Vec::new());
        let mut sends = self.take_sends();
        if let Ok(running) = &self.run {
            sends.extend(running.live.held.borrow().iter().map(|&held| KeySend { usage: usage_of(held), down: false }));
        }
        sends
    }

    fn with_running(&mut self, act: impl FnOnce(&mut Running) -> Result<()>) {
        if let Ok(running) = &mut self.run
            && let Err(e) = contained(|| act(running))
        {
            eprintln!("error: {}: {e:#}", self.label);
            self.run = Err(format!("{e:#}"));
        }
    }
}

impl Running {
    fn show(&mut self, keys: Vec<ShownKey>) -> Result<()> {
        let wanted: BTreeMap<usize, ShownKey> = keys.into_iter().map(|key| (key.slot, key)).collect();
        let gone: Vec<usize> = self.shown.iter().filter(|(slot, shown)| wanted.get(slot) != Some(&shown.key)).map(|(&slot, _)| slot).collect();
        for slot in gone {
            let shown = self.shown.remove(&slot).expect("listed from shown");
            if let Some(cleanup) = &shown.cleanup {
                self.live.vm.call::<()>(cleanup, ()).with_context(|| format!("stopping the key {}", shown.key.key))?;
            }
        }
        for (slot, key) in wanted {
            if !self.shown.contains_key(&slot) {
                let shown = self.live.create(key)?;
                self.shown.insert(slot, shown);
            }
        }
        Ok(())
    }

    fn press(&mut self, slot: usize, down: bool) -> Result<()> {
        let Some(shown) = self.shown.get(&slot) else { return Ok(()) };
        let press = shown.handlers.borrow().press.clone();
        if let Some(press) = press {
            self.live.vm.call::<()>(&press, down).with_context(|| format!("in the key {}'s on_press", shown.key.key))?;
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
            let on_draw = shown.handlers.borrow().draw.clone();
            let commands = match on_draw {
                Some(on_draw) => {
                    let ui = shown.ui.clone();
                    let call = |draw: &Function, size| vm.call::<()>(draw, size);
                    let mut measure = Measurer { font, images: &mut shown.images, read: &read };
                    shown.ui.run_draw(&mut measure, &call, || vm.call::<()>(&on_draw, ui).with_context(|| format!("in the key {}'s on_draw", shown.key.key)))?
                }
                None => Vec::new(),
            };
            let pixmap = draw::render(&commands, shown.key.size, font, &mut shown.images, &read, &mut shown.scrolls, now)?;
            drawn.push((shown.key.clone(), pixmap));
        }
        Ok(drawn)
    }
}

impl Live {
    fn start<F: Format>(package: &Rc<Package<F>>) -> Result<Self> {
        let source = package.keyboard_script()?.unwrap_or_default();
        let bridge = package.bridge_script()?;
        let definitions = Rc::new(RefCell::new(BTreeMap::new()));
        let sends = Rc::new(RefCell::new(Vec::new()));
        let held = Rc::new(RefCell::new(BTreeSet::new()));
        let declaring = Rc::new(Cell::new(true));
        let start = KeyboardStart { source: &source, bridge: bridge.as_deref(), sending: Sending::Nothing, print: None, live: false };
        let KeyboardVm { vm, .. } = start_keyboard(start, &[], |vm, api| {
            let lua = vm.lua();
            lua.globals().set("path", crate::path::path_api(lua)?).lua_context("installing path")?;
            lua.globals().set("sprite", crate::sprite::sprite_api(lua, PackageResources::of(package))?).lua_context("installing sprite")?;
            install_key_api(lua, api, &definitions, &declaring)?;
            install_send_api(lua, api, &sends, &held)?;
            vm.install_resources(api, ResourceKind::Keyboard, &[], &PackageResources::of(package))
        })?;
        declare_designed(&vm, package)?;
        declaring.set(false);
        Ok(Self { definitions, sends, held, vm })
    }

    fn declared(&self) -> DeclaredKeys {
        self.definitions
            .borrow()
            .iter()
            .map(|(id, definition)| (id.clone(), DeclaredKey { title: definition.title.clone(), prevents_default: definition.prevents_default }))
            .collect()
    }

    fn create(&self, key: ShownKey) -> Result<Shown> {
        let create = match self.definitions.borrow().get(&key.key) {
            Some(definition) => definition.create.clone(),
            None => bail!("the script declares no key {}", key.key),
        };
        let lua = self.vm.lua();
        let ui = Ui::new(key.size.0, key.size.1);
        let handlers = Rc::new(RefCell::new(Handlers::default()));
        let table = key_table(lua, &ui, &handlers, key.size)?;
        let options = json_to_value(lua, &serde_json::Value::Object(key.options.clone()))?;
        let set_options = json_to_value(lua, &serde_json::Value::Object(key.set_options.clone()))?;
        let cleanup = self.vm.call::<Option<Function>>(&create, (table, options, set_options)).with_context(|| format!("starting the key {}", key.key))?;
        Ok(Shown { key, handlers, cleanup, ui, images: ResourceCache::new(), scrolls: Scrolls::default() })
    }
}

/// Declares each designed key as a key that draws its look, the way `keyboard.luau` would.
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
        script.key(d.id, {
            title = d.title,
            prevents_default = false,
            create = function(key)
                local shown_at = os.clock()
                key.on_draw(function(ui)
                    if animation then
                        ui:sprite(animation, { time = os.clock() - shown_at, size = key.size, tint = tint })
                    elseif d.icon then
                        ui:image(look, { size = key.size * ICON_SHARE, offset = key.size * 0.5, pivot = 0.5, tint = tint })
                    else
                        ui:image(look, { size = key.size, tint = tint })
                    end
                end)
                return nil
            end,
        })
    end
end
"#;

fn declare_designed<F: Format>(vm: &Vm, package: &Rc<Package<F>>) -> Result<()> {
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
        entry.raw_set("id", key.id.as_str()).lua_context("listing designed keys")?;
        entry.raw_set("title", key.title.as_str()).lua_context("listing designed keys")?;
        entry.raw_set("path", path_key(&key.look)).lua_context("listing designed keys")?;
        entry.raw_set("sprite", sprite).lua_context("listing designed keys")?;
        entry.raw_set("icon", key.look.ends_with(".svg")).lua_context("listing designed keys")?;
        entry.raw_set("tint", key.tint.as_deref()).lua_context("listing designed keys")?;
        list.raw_push(entry).lua_context("listing designed keys")?;
    }
    let declare: Function = vm.load(DESIGNED_KEYS, "designed keys")?;
    vm.call::<()>(&declare, list).context("declaring the designed keys")
}

/// `script.key`, which only works while the script first runs.
fn install_key_api(lua: &Lua, api: &Table, definitions: &Rc<RefCell<BTreeMap<String, Definition>>>, declaring: &Rc<Cell<bool>>) -> Result<()> {
    let (definitions, declaring) = (Rc::clone(definitions), Rc::clone(declaring));
    let key = lua
        .create_function(move |_, (id, definition): (String, Table)| {
            if !declaring.get() {
                return Err(mlua::Error::runtime("script.key only works while keyboard.luau first runs"));
            }
            let definition = Definition {
                title: definition.get("title")?,
                prevents_default: definition.get("prevents_default")?,
                create: definition.get("create")?,
            };
            if definitions.borrow_mut().insert(id.clone(), definition).is_some() {
                return Err(mlua::Error::runtime(format!("script.key declares {id} twice")));
            }
            Ok(())
        })
        .lua_context("creating script.key")?;
    api.raw_set("key", key).lua_context("creating script.key")
}

/// `script.send`, `script.hold` and `script.release`.
fn install_send_api(lua: &Lua, api: &Table, sends: &Rc<RefCell<Vec<KeySend>>>, held: &Rc<RefCell<BTreeSet<SendUsageKey>>>) -> Result<()> {
    let parse = |code: &str| send_usage(code).ok_or_else(|| mlua::Error::runtime(format!("{code} isn't a key code the keyboard can send, such as KC_F13 or KC_MEDIA_PLAY_PAUSE")));
    let queue = Rc::clone(sends);
    let send = lua
        .create_function(move |_, code: String| {
            let usage = parse(&code)?;
            queue.borrow_mut().extend([KeySend { usage, down: true }, KeySend { usage, down: false }]);
            Ok(())
        })
        .lua_context("creating script.send")?;
    let (queue, holding) = (Rc::clone(sends), Rc::clone(held));
    let hold = lua
        .create_function(move |_, code: String| {
            let usage = parse(&code)?;
            if holding.borrow_mut().insert(usage_key(usage)) {
                queue.borrow_mut().push(KeySend { usage, down: true });
            }
            Ok(())
        })
        .lua_context("creating script.hold")?;
    let (queue, holding) = (Rc::clone(sends), Rc::clone(held));
    let release = lua
        .create_function(move |_, code: String| {
            let usage = parse(&code)?;
            if holding.borrow_mut().remove(&usage_key(usage)) {
                queue.borrow_mut().push(KeySend { usage, down: false });
            }
            Ok(())
        })
        .lua_context("creating script.release")?;
    api.raw_set("send", send).lua_context("creating script.send")?;
    api.raw_set("hold", hold).lua_context("creating script.hold")?;
    api.raw_set("release", release).lua_context("creating script.release")
}

/// The `key` a shown key's `create` gets.
fn key_table(lua: &Lua, ui: &Ui, handlers: &Rc<RefCell<Handlers>>, (w, h): (u32, u32)) -> Result<Table> {
    let table = lua.create_table().lua_context("creating a key")?;
    table.raw_set("size", vector((w as f32, h as f32))).lua_context("creating key.size")?;
    let drawn = Rc::clone(handlers);
    let on_draw = lua.create_function(move |_, callback: Function| {
        drawn.borrow_mut().draw = Some(callback);
        Ok(())
    });
    let pressed = Rc::clone(handlers);
    let on_press = lua.create_function(move |_, callback: Function| {
        pressed.borrow_mut().press = Some(callback);
        Ok(())
    });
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
    for (name, function) in [("on_draw", on_draw), ("on_press", on_press), ("redraw", redraw), ("request_frame", request_frame)] {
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

    fn key_set(name: &str, script: &str) -> (Scratch, Installed) {
        designed_set(name, script, "[]", &[])
    }

    /// `designed`: the manifest's designed keys as JSON. `files`: keyboard resources and their bytes.
    fn designed_set(name: &str, script: &str, designed: &str, files: &[(&str, &[u8])]) -> (Scratch, Installed) {
        let dir = std::env::temp_dir().join(format!("glassdeck-key-set-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let manifest = format!(
            r#"{{ "format": 1, "api": "0.3.0", "id": "local.user.test", "title": "Test", "version": "1.0.0", "type": "key_set", "details": {{ "format": 1, "designed": {designed} }} }}"#
        );
        fs::write(dir.join("src/manifest.json"), manifest).unwrap();
        fs::write(dir.join("src/keyboard.luau"), script).unwrap();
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

    const PLAY: &str = r##"
        local started = 0
        script.key("play", {
            title = "Play",
            prevents_default = true,
            create = function(key, options, set_options)
                started += 1
                local down = false
                key.on_draw(function(ui)
                    local width = if down then ui.size.x else ui.size.x / 2
                    ui:rect({ size = vector.create(width, ui.size.y), fill = color.hex(options.color) })
                end)
                key.on_press(function(pressed)
                    down = pressed
                    if pressed then script.send("KC_MEDIA_PLAY_PAUSE") end
                    key.redraw()
                end)
                return function() script.release("KC_LEFT_SHIFT") end
            end,
        })
        script.key("shift", { title = "Shift", prevents_default = false, create = function(key)
            key.on_press(function(pressed) if pressed then script.hold("KC_LEFT_SHIFT") end end)
        end })
    "##;

    fn shown(slot: usize, key: &str, color: &str) -> ShownKey {
        let options = serde_json::json!({ "color": color }).as_object().unwrap().clone();
        ShownKey { slot, key: key.into(), options, set_options: Options::new(), size: (10, 4) }
    }

    fn red_columns(pixmap: &Pixmap) -> usize {
        (0..pixmap.width()).filter(|&x| pixmap.pixel(x, 0).is_some_and(|p| p.red() == 255 && p.alpha() == 255)).count()
    }

    #[test]
    fn a_set_declares_its_keys_and_refuses_late_or_twice() {
        let (_scratch, installed) = key_set("declares", PLAY);
        let declared = declare(&installed.package).unwrap();
        assert_eq!(declared["play"], DeclaredKey { title: "Play".into(), prevents_default: true });
        assert!(!declared["shift"].prevents_default);

        let (_scratch, twice) = key_set("twice", r#"for _ = 1, 2 do script.key("a", { title = "A", prevents_default = false, create = function() end }) end"#);
        assert!(format!("{:#}", declare(&twice.package).unwrap_err()).contains("twice"));
    }

    #[test]
    fn a_shown_key_draws_hears_presses_and_sends() {
        let (_scratch, installed) = key_set("shown", PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed);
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
        assert_eq!(set.error(), None);
    }

    #[test]
    fn a_key_shown_differently_starts_again_and_unloading_lets_go() {
        let (_scratch, installed) = key_set("again", PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed);
        set.show(vec![shown(7, "play", "#ff0000"), shown(8, "shift", "#ff0000")]);
        set.draw(font);
        set.show(vec![shown(7, "play", "#00ff00"), shown(8, "shift", "#ff0000")]);
        let drawn = set.draw(font);
        assert_eq!((drawn.len(), red_columns(&drawn[0].1)), (1, 0), "only the changed key draws again, green now");

        set.press(8, true);
        let shift = SendUsage::Key(0xe1);
        assert_eq!(set.take_sends(), [KeySend { usage: shift, down: true }]);
        assert_eq!(set.unload(), [KeySend { usage: shift, down: false }], "play's cleanup released it");
    }

    #[test]
    fn a_failing_key_stops_its_set() {
        let (_scratch, installed) = key_set("fails", r#"script.key("bad", { title = "Bad", prevents_default = false, create = function() error("no") end })"#);
        let mut set = KeySet::start(installed);
        set.show(vec![shown(1, "bad", "#ff0000")]);
        assert!(set.error().is_some_and(|e| e.contains("starting the key bad")));
        let (_scratch, installed) = key_set("unknown", PLAY);
        let mut unknown = KeySet::start(installed);
        unknown.show(vec![shown(1, "rewind", "#ff0000")]);
        assert!(unknown.error().is_some_and(|e| e.contains("no key rewind")));
    }

    const WHITE_SQUARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="#fff"/></svg>"##;

    #[test]
    fn a_designed_key_draws_its_look_tinted() {
        let designed = r##"[{ "id": "replay", "title": "Replay", "look": "icons/replay.svg", "tint": "#ff0000ff" }]"##;
        let (_scratch, installed) = designed_set("designed", "-- only designed keys", designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        let declared = declare(&installed.package).unwrap();
        assert_eq!(declared["replay"], DeclaredKey { title: "Replay".into(), prevents_default: false });

        let mut set = KeySet::start(installed);
        set.show(vec![ShownKey { slot: 2, key: "replay".into(), options: Options::new(), set_options: Options::new(), size: (8, 8) }]);
        let drawn = set.draw(crate::built_in_font());
        assert_eq!(set.error(), None);
        let middle = drawn[0].1.pixel(4, 4).unwrap();
        assert_eq!((middle.red(), middle.green(), middle.blue(), middle.alpha()), (255, 0, 0, 255), "the icon, tinted red");
        assert_eq!(drawn[0].1.pixel(0, 0).unwrap().alpha(), 0, "an icon takes half the key, centred");
    }

    #[test]
    fn a_key_drawn_alone_can_be_pressed() {
        let (_scratch, installed) = key_set("alone", PLAY);
        let font = crate::built_in_font();
        let up = KeySet::draw_alone(installed.clone(), shown(0, "play", "#ff0000"), false, font).unwrap();
        let down = KeySet::draw_alone(installed, shown(0, "play", "#ff0000"), true, font).unwrap();
        assert_eq!((red_columns(&up), red_columns(&down)), (5, 10));
    }

    #[test]
    fn each_key_of_a_set_draws_by_its_name() {
        let designed = r##"[{ "id": "replay", "title": "Replay", "look": "icons/replay.svg" }]"##;
        let (_scratch, installed) = designed_set("each", PLAY, designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        let keys = vec![shown(0, "play", "#ff0000"), ShownKey { slot: 1, key: "replay".into(), options: Options::new(), set_options: Options::new(), size: (8, 8) }];
        let mut drawn = KeySet::draw_each(installed, keys, crate::built_in_font()).unwrap();
        drawn.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(drawn.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["play", "replay"]);
        assert_eq!(red_columns(&drawn[0].1), 5);
    }

    #[test]
    fn a_designed_key_needs_its_look() {
        let designed = r#"[{ "id": "gone", "title": "Gone", "look": "icons/gone.svg" }]"#;
        let (_scratch, installed) = designed_set("lookless", "-- only designed keys", designed, &[]);
        assert!(format!("{:#}", declare(&installed.package).unwrap_err()).contains("isn't one of its resources"));
    }
}
