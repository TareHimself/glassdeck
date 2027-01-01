//! A layer's own `keyboard.luau`: it switches the layer's sub-layers through `sublayers`, and fills the
//! dynamic ones with the actions its `config.luau` declares. It hears its `host.luau` on `bridge`, and
//! can't send it anything.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use glassdeck_key_layers::Options;
use glassdeck_key_layers::details::{LayerDetails, SubLayerKeys, SubLayerName};
use glassdeck_key_layers::sub_layers::{OwnKey, OwnKeys, SubLayersNow};
use glassdeck_layout::Variant;
use glassdeck_layout::key_id::{KeyId, is_on_other_keyboards};
use glassdeck_luau::events::Event;
use glassdeck_luau::messages::ScriptMessages;
use glassdeck_luau::options::{KeySetConfig, type_name, values_of_table};
use glassdeck_luau::{LuaResultExt, Print, ScriptError, Vm, strict};
use glassdeck_package::{Board, Kind};
use mlua::{Table, UserData, UserDataFields, UserDataMethods, Value};

use crate::Installed;
use crate::keys::{DroppedOptions, KeySend, Keys, KeysScript, KeyKinds, SharedPresses, ShownKey, read_config};
use crate::run::PackageScript;

/// A layer's running script. Field order matters: the Lua values drop before the VM in `keys` that owns them.
pub struct RunningLayer {
    messages: ScriptMessages,
    unload: Event,
    sub_layers: SharedSubLayers,
    /// What `take_sub_layers` last gave
    taken: Option<SubLayersNow>,
    keys: Keys,
}

type SharedSubLayers = Rc<RefCell<SubLayersNow>>;

impl AsRef<Keys> for RunningLayer {
    fn as_ref(&self) -> &Keys {
        &self.keys
    }
}

impl AsMut<Keys> for RunningLayer {
    fn as_mut(&mut self) -> &mut Keys {
        &mut self.keys
    }
}

pub type LayerScript = KeysScript<RunningLayer>;

/// What a layer's script leaves when it's unloaded.
pub struct Unloaded {
    pub sends: Vec<KeySend>,
    /// The error that stopped it, before or in `script.on_unload`, unless `take_stop` gave it already
    pub error: Option<ScriptError>,
}

impl LayerScript {
    /// Never fails: a layer whose script can't start has stopped from the beginning, and `error` says why.
    pub fn start(installed: Installed, keyboard: Variant, print: Print) -> Self {
        Self::start_as(installed, |package, presses| RunningLayer::start(package, keyboard, presses, print))
    }

    /// The memory the script's VM uses, in bytes. None once it has stopped.
    pub fn used_memory(&self) -> Option<usize> {
        self.run.running().map(|running| running.keys.vm().used_memory())
    }

    /// One that isn't run, because its package is blocked.
    pub fn blocked(installed: Installed, error: &str) -> Self {
        Self::blocked_as(installed, error)
    }

    pub fn deliver_message(&mut self, message: u16, payload: &[u8]) {
        self.run.with(|running| running.messages.deliver(running.keys.vm(), message, payload));
    }

    /// Starts the script's own keys that are newly shown, and stops the ones no longer shown.
    pub fn show(&mut self, keys: Vec<ShownKey>) -> DroppedOptions {
        let mut dropped = DroppedOptions::default();
        self.run.with(|running| running.keys.show(keys, &mut dropped));
        dropped
    }

    /// The sub-layers as the script has them, if that changed since the last call. A script that stopped has none.
    pub fn take_sub_layers(&mut self) -> Option<SubLayersNow> {
        let running = self.run.running_mut()?;
        let now = running.sub_layers.borrow().clone();
        (running.taken.as_ref() != Some(&now)).then(|| running.taken.insert(now).clone())
    }

    /// Runs `script.on_unload`, unless the script stopped before, and lets go of the keys it holds. The error
    /// is why the script stopped, if `take_stop` hasn't given that yet.
    pub fn unload(mut self) -> Unloaded {
        self.run.with(|running| match running.unload.callback() {
            Some(callback) => running.keys.vm().call::<()>(&callback, ()).context("in script.on_unload"),
            None => Ok(()),
        });
        let error = self.take_stop();
        Unloaded { error, sends: self.let_go() }
    }
}

impl RunningLayer {
    fn start(package: &Rc<Board>, keyboard: Variant, presses: &SharedPresses, print: Print) -> Result<Self> {
        let Kind::Layer(details) = &package.manifest().kind else { bail!("{} isn't a layer", package.id()) };
        let config = Rc::new(read_config(package)?);
        config.check_for_layer()?;
        let on = details.sub_layers().iter().filter(|sub_layer| sub_layer.on_by_default).map(|sub_layer| sub_layer.name.clone()).collect();
        let sub_layers: SharedSubLayers = Rc::new(RefCell::new(SubLayersNow { on, ..SubLayersNow::default() }));
        let unload = Event::new("unload");
        let filling = Rc::new(Filling { config: Rc::clone(&config), keyboard, skipped: RefCell::default(), log: Rc::clone(&print) });
        let (keys, messages) = Keys::start(package, KeyKinds::new(&config, []), presses, print, &[&unload], |vm, _| install_sub_layers(vm, details, &sub_layers, &filling))?;
        Ok(Self { messages, unload, sub_layers, taken: None, keys })
    }
}

/// `sublayers`, with each of the layer's sub-layers by name.
fn install_sub_layers(vm: &Vm, details: &LayerDetails, now: &SharedSubLayers, filling: &Rc<Filling>) -> Result<()> {
    let lua = vm.lua();
    let table = lua.create_table().lua_context("creating sublayers")?;
    for sub_layer in details.sub_layers() {
        let filling = matches!(sub_layer.keys, SubLayerKeys::Dynamic).then(|| Rc::clone(filling));
        table.raw_set(sub_layer.name.as_str(), ScriptSubLayer { name: sub_layer.name.clone(), now: Rc::clone(now), filling }).lua_context("creating sublayers")?;
    }
    let names = details.sub_layers().iter().map(|sub_layer| sub_layer.name.to_string()).collect();
    strict(lua, &table, names, |name, known| format!("this layer has no sub-layer called {name:?}; it has {known}"))?;
    table.set_readonly(true);
    lua.globals().set("sublayers", table).lua_context("installing sublayers")
}

/// `sublayers.<name>`.
struct ScriptSubLayer {
    name: SubLayerName,
    now: SharedSubLayers,
    /// None for a fixed one, which the script can't fill
    filling: Option<Rc<Filling>>,
}

impl UserData for ScriptSubLayer {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("active", |_, this| Ok(this.now.borrow().on.contains(&this.name)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("set_active", |_, this, on: bool| {
            let mut now = this.now.borrow_mut();
            if on {
                now.on.insert(this.name.clone());
            } else {
                now.on.remove(&this.name);
            }
            Ok(())
        });
        methods.add_method("set_keys", |_, this, keys: Table| {
            let name = &this.name;
            let filling = this.filling.as_ref().ok_or_else(|| mlua::Error::runtime(format!("{name} is a fixed sub-layer, so a script can't fill it: only a dynamic one has set_keys")))?;
            let keys = filling.read(&keys).map_err(|why| mlua::Error::runtime(format!("sublayers.{name}:set_keys: {why}")))?;
            this.now.borrow_mut().filled.insert(name.clone(), keys);
            Ok(())
        });
    }
}

/// What it takes to read the keys a script gives `set_keys`.
struct Filling {
    config: Rc<KeySetConfig>,
    keyboard: Variant,
    /// The keys this keyboard lacks that the log has already said it leaves out
    skipped: RefCell<BTreeSet<String>>,
    log: Print,
}

impl Filling {
    fn read(&self, keys: &Table) -> Result<OwnKeys, String> {
        let mut read = OwnKeys::new();
        for pair in keys.pairs::<Value, Value>() {
            let (key, own) = pair.map_err(|e| e.to_string())?;
            let Value::String(name) = &key else { return Err(format!("its keys go by their id, such as F7, not by a {}", type_name(&key))) };
            let name = name.to_str().map_err(|e| e.to_string())?.to_owned();
            let own = self.read_own(&name, own)?;
            match self.key_here(&name)? {
                Some(key) => {
                    read.insert(key, own);
                }
                None => self.log_skipped(name),
            }
        }
        Ok(read)
    }

    /// The key called `name`, or None if this keyboard doesn't have it.
    fn key_here(&self, name: &str) -> Result<Option<KeyId>, String> {
        if is_on_other_keyboards(name) {
            return Ok(None);
        }
        let key = KeyId::parse(name).map_err(|why| why.to_string())?;
        if key.sends().is_none() {
            return Err(format!("nothing can be put on {key}, because the keyboard needs it to switch layers"));
        }
        Ok(key.position(self.keyboard).map(|_| key))
    }

    fn log_skipped(&self, name: String) {
        if !self.skipped.borrow().contains(&name) {
            (self.log)(format!("this keyboard has no {name}, so set_keys leaves it out"));
            self.skipped.borrow_mut().insert(name);
        }
    }

    /// `{ id = "label", options = { text = "Gear" } }`, on the key called `on`.
    fn read_own(&self, on: &str, own: Value) -> Result<OwnKey, String> {
        const WRITE: &str = "write { id = \"...\", options = { ... } }";
        let Value::Table(own) = own else { return Err(format!("{on} is a {}: {WRITE}", type_name(&own))) };
        let (mut id, mut options) = (None, None);
        for pair in own.pairs::<Value, Value>() {
            match pair.map_err(|e| e.to_string())? {
                (Value::String(field), Value::String(value)) if field == "id" => id = Some(value.to_str().map_err(|e| e.to_string())?.to_owned()),
                (Value::String(field), Value::Table(table)) if field == "options" => options = Some(table),
                (field, value) => {
                    let field = field.to_string().map_err(|e| e.to_string())?;
                    return Err(format!("{on} can't have {field} as a {}: {WRITE}", type_name(&value)));
                }
            }
        }
        let id = id.ok_or_else(|| format!("{on} has no id: {WRITE}"))?;
        let Some(action) = self.config.action(&id) else {
            let declared: Vec<&str> = self.config.actions.iter().map(|action| action.id.as_str()).collect();
            let declared = if declared.is_empty() { "none".to_owned() } else { declared.join(", ") };
            return Err(format!("{on} has {id}, which isn't an action config.luau declares (it declares: {declared})"));
        };
        let values = options.map(|table| values_of_table(&action.panel, &table)).transpose().map_err(|why| format!("{on} has the action {id}: {why}"))?.unwrap_or_default();
        let options: Options = values.into_iter().map(|(path, value)| (path, value.to_json())).collect();
        Ok(OwnKey { id, options: Arc::new(options), prevents_default: action.prevents_default })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use glassdeck_layout::usage::SendUsage;
    use glassdeck_package::{BoardPictures, NothingToCompile, pack_folder};
    use serde_json::json;

    use glassdeck_luau::no_print;

    use std::time::Instant;

    use super::*;
    use crate::keys::NamedKey;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const CONFIG: &str = r#"
        action("label", "Label", { prevents_default = true }, function()
            option("text", field.text(""))
            section("look", "Look", function() option("size", field.number(12)) end)
        end)
    "#;
    const BRIDGE: &str = "export type mode = KeyboardState<string>";

    fn layer(name: &str, script: &str) -> (Scratch, Installed) {
        layer_with(name, CONFIG, script)
    }

    fn layer_with(name: &str, config: &str, script: &str) -> (Scratch, Installed) {
        let dir = std::env::temp_dir().join(format!("glassdeck-layer-script-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let manifest = json!({ "format": 1, "api": "0.3.0", "id": "local.user.game", "title": "Game", "version": "1.0.0", "type": "layer", "details": { "format": 1, "sub_layers": [
            { "name": "combat", "type": "fixed", "on_by_default": false, "slots": {} },
            { "name": "binds", "type": "dynamic", "on_by_default": false },
            { "name": "flight", "type": "fixed", "on_by_default": true, "slots": {} },
        ] } });
        fs::write(dir.join("src/manifest.json"), manifest.to_string()).unwrap();
        for (file, text) in [("config.luau", config), ("keyboard.luau", script), ("bridge.luau", BRIDGE)] {
            fs::write(dir.join("src").join(file), text).unwrap();
        }
        let deck = pack_folder(&dir.join("src"), &dir.join("layer.deck")).unwrap();
        let board = deck.write_board(&dir.join("layer.board"), NothingToCompile, BoardPictures::AsTheyAre).unwrap();
        let modified = fs::metadata(board.path().unwrap()).unwrap().modified().unwrap();
        (Scratch(dir), Installed { package: Rc::new(board), modified })
    }

    fn started(name: &str, script: &str) -> (Scratch, LayerScript) {
        let (scratch, installed) = layer(name, script);
        (scratch, LayerScript::start(installed, Variant::Ansi, no_print()))
    }

    fn mode(to: &str) -> Vec<u8> {
        glassdeck_messages::encode(&glassdeck_messages::parse(BRIDGE).unwrap().0[0].shape, &glassdeck_messages::Value::String(to.into()))
    }

    fn on(now: &SubLayersNow) -> Vec<&str> {
        now.on.iter().map(SubLayerName::as_str).collect()
    }

    #[test]
    fn a_script_switches_its_sub_layers_and_starts_with_the_defaults() {
        let (_scratch, mut layer) = started("switches", r#"
            assert(sublayers.flight.active and not sublayers.combat.active)
            bridge.on_mode(function(mode) sublayers.combat:set_active(mode == "combat") end)
        "#);
        assert_eq!(on(&layer.take_sub_layers().unwrap()), ["flight"]);
        layer.deliver_message(0, &mode("combat"));
        assert_eq!(on(&layer.take_sub_layers().unwrap()), ["combat", "flight"]);
        layer.deliver_message(0, &mode("combat"));
        assert_eq!(layer.take_sub_layers(), None, "nothing changed");
        assert_eq!(layer.error(), None);
    }

    #[test]
    fn a_script_replaces_all_the_keys_of_a_dynamic_sub_layer() {
        let (_scratch, mut layer) = started("fills", r#"
            sublayers.binds:set_keys({ F7 = { id = "label" }, F8 = { id = "label" } })
            sublayers.binds:set_keys({ N = { id = "label", options = { text = "Gear", look = { size = 9 } } } })
            bridge.on_mode(function() sublayers.binds:set_keys({}) end)
        "#);
        let binds = SubLayerName::parse("binds").unwrap();
        let now = layer.take_sub_layers().unwrap();
        let options = json!({ "text": "Gear", "look.size": 9.0 }).as_object().unwrap().clone();
        assert_eq!(now.filled[&binds], OwnKeys::from([(KeyId::parse("N").unwrap(), OwnKey { id: "label".into(), options: Arc::new(options), prevents_default: true })]));
        layer.deliver_message(0, &mode("any"));
        assert!(layer.take_sub_layers().unwrap().filled[&binds].is_empty());
    }

    #[test]
    fn a_key_this_keyboard_lacks_is_skipped_and_logged_once() {
        let (_scratch, installed) = layer("numpad", r#"
            for _ = 1, 2 do
                sublayers.binds:set_keys({ Numpad8 = { id = "label" }, Pause = { id = "label" }, F13 = { id = "label" }, F7 = { id = "label" } })
            end
        "#);
        let printed = Rc::new(RefCell::new(Vec::new()));
        let lines = Rc::clone(&printed);
        let mut layer = LayerScript::start(installed, Variant::Ansi, Rc::new(move |line| lines.borrow_mut().push(line)));
        assert_eq!(layer.take_sub_layers().unwrap().filled.into_values().next().unwrap().len(), 1);
        let mut printed = printed.borrow().clone();
        printed.sort();
        assert_eq!(printed, ["F13", "Numpad8", "Pause"].map(|key| format!("this keyboard has no {key}, so set_keys leaves it out")));
    }

    #[test]
    fn a_mistake_stops_the_script_and_says_what_it_is() {
        for (script, says) in [
            ("sublayers.fight:set_active(true)", "this layer has no sub-layer called \"fight\"; it has combat, binds, flight"),
            ("sublayers.combat:set_keys({})", "combat is a fixed sub-layer, so a script can't fill it"),
            ("sublayers.binds:set_keys({ KC_F7 = { id = 'label' } })", "sublayers.binds:set_keys: KC_F7 isn't a key id: write F7"),
            ("sublayers.binds:set_keys({ LeftFn = { id = 'label' } })", "nothing can be put on LeftFn"),
            ("sublayers.binds:set_keys({ { id = 'label' } })", "its keys go by their id, such as F7"),
            ("sublayers.binds:set_keys({ F7 = 'label' })", "F7 is a string: write { id ="),
            ("sublayers.binds:set_keys({ F7 = { options = {} } })", "F7 has no id"),
            ("sublayers.binds:set_keys({ F7 = { id = 'label', text = 'Gear' } })", "F7 can't have text as a string"),
            ("sublayers.binds:set_keys({ Numpad1 = { id = 'lable' } })", "Numpad1 has lable, which isn't an action config.luau declares (it declares: label)"),
            ("sublayers.binds:set_keys({ F7 = { id = 'label', options = { txt = 'a' } } })", "F7 has the action label: no option txt (it has: text, look)"),
            ("sublayers.binds:set_keys({ F7 = { id = 'label', options = { text = 1 } } })", "the option text can't hold a number: it's a text option"),
            ("sublayers.binds:set_keys({ F7 = { id = 'label', options = { look = { size = 'big' } } } })", "the option look.size can't hold a string: it's a number option"),
            ("layers.controlled.Music:set_active(true)", "attempt to index nil with 'controlled'"),
            ("host.bridge.say(1)", "attempt to index nil with 'bridge'"),
        ] {
            let (_scratch, mut layer) = started("mistake", script);
            assert!(layer.error().is_some_and(|error| error.message.contains(says)), "{script}: {:?}", layer.error());
            assert_eq!(layer.take_sub_layers(), None);
        }
    }

    #[test]
    fn a_layer_has_no_options_of_its_own() {
        let (_scratch, installed) = layer_with("options", "option('speed', field.number(1))", "");
        let layer = LayerScript::start(installed, Variant::Ansi, no_print());
        assert!(layer.error().is_some_and(|error| error.message.contains("the option speed is outside an action")), "{:?}", layer.error());
    }

    fn shown(slot: usize) -> ShownKey {
        let id = KeyId::at(slot, Variant::Ansi).unwrap();
        ShownKey { slot, on: NamedKey { id, label: id.to_string() }, id: "label".into(), options: Arc::default(), set_options: Arc::default(), size: (10, 4) }
    }

    #[test]
    fn its_own_keys_draw_and_hear_presses_and_unloading_lets_go() {
        let (_scratch, mut layer) = started("unloads", r#"
            script.actions.label.on_draw(function(key, ui) ui:text(key.options.text .. key.label) end)
            script.actions.label.on_pressed(function() keyboard.hold(keyboard.keys.LeftShift) end)
            script.on_unload(function() keyboard.send(keyboard.keys.F13) end)
        "#);
        let _ = layer.show(vec![shown(7)]);
        assert_eq!(layer.draw(crate::built_in_font()).len(), 1);
        layer.press(7, true);
        assert_eq!(layer.error(), None);
        let (shift, f13) = (SendUsage::Key(0xe1), SendUsage::Key(0x68));
        assert_eq!(layer.take_sends(), [KeySend { usage: shift, down: true }]);
        let Unloaded { sends, error } = layer.unload();
        assert_eq!((sends, error), (vec![KeySend { usage: f13, down: true }, KeySend { usage: f13, down: false }, KeySend { usage: shift, down: false }], None));
    }

    #[test]
    fn a_held_key_gets_its_release_when_it_isnt_shown_or_is_another_one_by_then() {
        let (_scratch, mut layer) = started("held", r#"
            script.actions.label.on_pressed(function() keyboard.hold(keyboard.keys.LeftShift) end)
            script.actions.label.on_released(function(key) assert(key.label == "F7") keyboard.release(keyboard.keys.LeftShift) end)
        "#);
        let shift = |down| KeySend { usage: SendUsage::Key(0xe1), down };
        let other = ShownKey { options: Arc::new(Options::from_iter([("text".to_owned(), json!("other"))])), on: NamedKey { label: "Other".into(), ..shown(7).on }, ..shown(7) };
        for then in [vec![], vec![other], vec![shown(8)], vec![shown(7)]] {
            let _ = layer.show(vec![shown(7)]);
            layer.press(7, true);
            let _ = layer.show(then);
            assert_eq!(layer.take_sends(), [shift(true)], "it's still held");
            layer.press(7, false);
            assert_eq!((layer.take_sends(), layer.error()), (vec![shift(false)], None));
            layer.press(7, false);
            assert_eq!(layer.take_sends(), [], "one press has one release");
        }
    }

    #[test]
    fn a_key_made_again_since_its_press_still_draws_and_animates_when_let_go() {
        for (n, on_released) in ["glow = 2 key.redraw()", "key.request_frame(function() glow = 2 end)"].into_iter().enumerate() {
            let (_scratch, mut layer) = started(&format!("held-redraw-{n}"), &format!(r##"
                local glow = 2
                script.actions.label.on_pressed(function(key) glow = 10 key.redraw() end)
                script.actions.label.on_released(function(key) {on_released} end)
                script.actions.label.on_draw(function(key, ui) ui:rect({{ size = vector.create(glow, 4), fill = color.hex("#ffffff") }}) end)
            "##));
            let look = |layer: &mut LayerScript| {
                layer.tick(Instant::now(), Some(std::time::Duration::from_millis(16)));
                layer.draw(crate::built_in_font()).into_iter().map(|(_, pixmap)| pixmap.data().to_vec()).collect::<Vec<_>>()
            };
            let _ = layer.show(vec![shown(7)]);
            let up = look(&mut layer);
            layer.press(7, true);
            let held = look(&mut layer);
            assert_ne!(up, held);
            let _ = layer.show(vec![]);
            let _ = layer.show(vec![shown(7)]);
            assert_eq!(look(&mut layer), held);
            layer.press(7, false);
            assert_eq!(look(&mut layer), up, "let go after it was made again");

            layer.press(7, true);
            let _ = layer.show(vec![]);
            layer.press(7, false);
            let _ = layer.show(vec![shown(7)]);
            assert_eq!(look(&mut layer), up, "let go while it wasn't shown");
            assert_eq!(layer.error(), None);
        }
    }

    #[test]
    fn a_keys_animation_ends_when_it_is_made_again() {
        let (_scratch, mut layer) = started("one-loop", r#"
            local steps, started = 0, {}
            script.on_unload(function() for _ = 1, steps do keyboard.send(keyboard.keys.F13) end end)
            script.actions.label.on_draw(function(key)
                local function step() steps += 1 key.request_frame(step) end
                if not started[key] then started[key] = true key.request_frame(step) end
            end)
        "#);
        let frame = |layer: &mut LayerScript| {
            layer.draw(crate::built_in_font());
            layer.tick(Instant::now(), Some(std::time::Duration::from_millis(16)));
        };
        for text in ["one", "two", "three"] {
            let options = Arc::new(Options::from_iter([("text".to_owned(), json!(text))]));
            let _ = layer.show(vec![ShownKey { options, ..shown(7) }]);
            frame(&mut layer);
        }
        let _ = layer.show(vec![]);
        let _ = layer.show(vec![shown(7)]);
        frame(&mut layer);
        let Unloaded { sends, error } = layer.unload();
        assert_eq!((sends.len(), error), (4 * 2, None), "one step a frame");
    }

    #[test]
    fn a_failing_unload_is_told_and_one_that_stopped_before_isnt_unloaded() {
        let (_scratch, layer) = started("unload-fails", "script.on_unload(function() error('no') end)");
        assert!(layer.unload().error.is_some_and(|error| error.context == "in script.on_unload"));
        let (_scratch, mut layer) = started("stopped-before", "script.on_unload(function() keyboard.send(keyboard.keys.F13) end) bridge.on_mode(function() error('broke') end)");
        layer.deliver_message(0, &mode("any"));
        assert!(layer.take_stop().is_some_and(|error| error.message.contains("broke")));
        let Unloaded { sends, error } = layer.unload();
        assert!(sends.is_empty() && error.is_none(), "it stopped for another reason, which was told then");
    }
}
