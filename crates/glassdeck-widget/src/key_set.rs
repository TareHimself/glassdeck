//! A key set: one package's `keyboard.luau` in its own VM. Its `config.luau` declares the actions and
//! their options; `keyboard.luau` handles each as `script.actions.<id>`, and every key a layer puts one
//! on draws like a tiny widget.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use anyhow::{Context, Result, ensure};
use fontdue::Font;
use glassdeck_key_layers::Options;
use glassdeck_key_layers::doc::{DeclaredKey, DeclaredKeys};
use glassdeck_luau::events::Event;
use glassdeck_luau::options::{KeySetConfig, Secrets, Values, current_changed_table, options_table};
use glassdeck_luau::{LuaResultExt, Print, Vm};
use glassdeck_package::{Format, Kind, Package, ResourceKind, SpriteFile, path_key};
use mlua::{Function, Lua, MultiValue, Table, Value};
use resvg::tiny_skia::Pixmap;

use crate::Installed;
use crate::keys::{DroppedOptions, KeySend, Keys, KeysScript, KeyKinds, SharedPresses, ShownKey, read_config};
use crate::run::PackageScript;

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
        let config = read_config(package)?;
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
}

/// A key set's running script. Field order matters: the Lua values drop before the VM in `keys` that owns them.
pub struct RunningSet {
    config: KeySetConfig,
    options: Event,
    /// The set options `script.on_options` last got
    set_values: Option<Values>,
    keys: Keys,
}

impl AsRef<Keys> for RunningSet {
    fn as_ref(&self) -> &Keys {
        &self.keys
    }
}

impl AsMut<Keys> for RunningSet {
    fn as_mut(&mut self) -> &mut Keys {
        &mut self.keys
    }
}

pub type KeySet = KeysScript<RunningSet>;

impl KeySet {
    /// Never fails: a set whose script can't start shows nothing, and `error` says why.
    pub fn start(installed: Installed, print: Print) -> Self {
        Self::start_as(installed, |package, presses| RunningSet::start(package, presses, print))
    }

    /// One that isn't run, because its package is blocked.
    pub fn blocked(installed: Installed, error: &str) -> Self {
        Self::blocked_as(installed, error)
    }

    /// Starts the keys newly shown and stops the ones no longer shown or shown differently.
    pub fn show(&mut self, keys: Vec<ShownKey>) -> DroppedOptions {
        let mut dropped = DroppedOptions::default();
        self.run.with(|running| running.show(keys, &mut dropped));
        dropped
    }

    /// One key's look, pressed or not, from a set started just for it. `dropped` is filled even if that fails.
    pub fn draw_alone(installed: Installed, key: ShownKey, pressed: bool, font: &Font, print: Print, dropped: &mut DroppedOptions) -> Result<Pixmap> {
        let mut set = Self::start(installed, print);
        let slot = key.slot;
        *dropped = set.show(vec![key]);
        if pressed {
            set.press(slot, true);
        }
        let drawn = set.draw(font).pop();
        if let Some(error) = set.error() {
            return Err(error.clone().into());
        }
        drawn.map(|(_, pixmap)| pixmap).context("the key drew nothing")
    }

    /// Each key's first look, for previews: one run of the set, each key in its own slot.
    pub fn draw_each(installed: Installed, keys: Vec<ShownKey>, font: &Font, print: Print, dropped: &mut DroppedOptions) -> Result<Vec<(String, Pixmap)>> {
        let mut set = Self::start(installed, print);
        let names: BTreeMap<usize, String> = keys.iter().map(|k| (k.slot, k.id.clone())).collect();
        *dropped = set.show(keys);
        let drawn = set.draw(font);
        if let Some(error) = set.error() {
            return Err(error.clone().into());
        }
        Ok(drawn.into_iter().filter_map(|(shown, pixmap)| names.get(&shown.slot).map(|name| (name.clone(), pixmap))).collect())
    }

    /// Stops every key, then lets go of whatever the script still holds.
    pub fn unload(mut self) -> Vec<KeySend> {
        self.run.with(|running| running.keys.show(Vec::new(), &mut DroppedOptions::default()));
        self.let_go()
    }
}

impl RunningSet {
    fn start<F: Format>(package: &Rc<Package<F>>, presses: &SharedPresses, print: Print) -> Result<Self> {
        let Declared { config, designed } = Declared::read(package)?;
        let options = Event::new("options");
        let kinds = KeyKinds::new(&config, designed.into_iter().map(|(id, _)| id));
        let (keys, _) = Keys::start(package, kinds, presses, print, &[&options], |vm, api| install_old_names(vm.lua(), api))?;
        draw_designed(&keys, package)?;
        Ok(Self { config, options, set_values: None, keys })
    }

    fn show(&mut self, keys: Vec<ShownKey>, dropped: &mut DroppedOptions) -> Result<()> {
        if let Some(first) = keys.iter().min_by_key(|key| key.slot) {
            self.give_set_options(&first.set_options, dropped)?;
        }
        self.keys.show(keys, dropped)
    }

    /// Hands `script.on_options` the set's options when they're new: one set of values for the whole set,
    /// from its first shown key's layer.
    fn give_set_options(&mut self, stored: &Options, dropped: &mut DroppedOptions) -> Result<()> {
        let panel = &self.config.panel;
        let values = dropped.values_of(panel.resolve_stored(stored), "the key set");
        let changed: Option<BTreeSet<String>> = match &self.set_values {
            Some(before) if *before == values => return Ok(()),
            Some(before) => Some(values.iter().filter(|(path, value)| before.get(*path) != Some(*value)).map(|(path, _)| path.clone()).collect()),
            None => None,
        };
        self.set_values = Some(values.clone());
        let Some(callback) = self.options.callback() else { return Ok(()) };
        let lua = self.keys.vm().lua();
        let options = options_table(lua, panel, &values, &Secrets::new())?;
        let changed = current_changed_table(lua, panel, changed.as_ref())?;
        self.keys.vm().call::<()>(&callback, (options, changed)).context("in script.on_options")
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

fn draw_designed<F: Format>(keys: &Keys, package: &Package<F>) -> Result<()> {
    let Kind::KeySet(details) = &package.manifest().kind else { return Ok(()) };
    if details.designed.is_empty() {
        return Ok(());
    }
    let resources = package.resources(ResourceKind::Keyboard);
    let vm: &Vm = keys.vm();
    let lua = vm.lua();
    let list = lua.create_table().lua_context("listing designed keys")?;
    for key in &details.designed {
        ensure!(resources.iter().any(|name| name.as_str() == key.look), "the designed key {} shows {}, which isn't one of its resources", key.id, key.look);
        let sprite = matches!(SpriteFile::of(&key.look), Some(SpriteFile::Sheet { .. }));
        let entry = lua.create_table().lua_context("listing designed keys")?;
        entry.raw_set("on_draw", keys.on_draw(&key.id)?).lua_context("listing designed keys")?;
        entry.raw_set("path", path_key(&key.look)).lua_context("listing designed keys")?;
        entry.raw_set("sprite", sprite).lua_context("listing designed keys")?;
        entry.raw_set("icon", key.look.ends_with(".svg")).lua_context("listing designed keys")?;
        entry.raw_set("tint", key.tint.as_deref()).lua_context("listing designed keys")?;
        list.raw_push(entry).lua_context("listing designed keys")?;
    }
    let declare: Function = vm.load(DESIGNED_KEYS, "designed keys")?;
    vm.call::<()>(&declare, list).context("drawing the designed keys")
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use std::sync::Arc;

    use glassdeck_layout::Variant;
    use glassdeck_layout::key_id::KeyId;
    use glassdeck_layout::usage::SendUsage;
    use glassdeck_package::pack_folder;

    use glassdeck_luau::no_print;

    use super::*;
    use crate::keys::NamedKey;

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
        let mut set = KeySet::start(installed, no_print());
        let _ = set.show(vec![shown(7, "play", "#ff0000")]);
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
        (scratch, KeySet::start(installed, no_print()))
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
            assert!(set.error().is_some_and(|e| e.message.contains(says)), "{config} {script}: {:?}", set.error());
        }
    }

    #[test]
    fn an_action_sends_holds_and_releases_keys_by_their_id() {
        let script = "
            script.actions.go.on_pressed(function(key) keyboard.send(keyboard.keys.F13) keyboard.hold(keyboard.keys.LeftCtrl) keyboard.send(key.id) end)
            script.actions.go.on_released(function() keyboard.release(keyboard.keys.LeftCtrl) end)
        ";
        let (_scratch, mut set) = started("sends", "action('go', 'Go')", script);
        let _ = set.show(vec![shown(7, "go", "#ff0000")]);
        let (f13, ctrl, f7) = (SendUsage::Key(0x68), SendUsage::Key(0xe0), SendUsage::Key(0x40));
        set.press(7, true);
        let tap = |usage| [KeySend { usage, down: true }, KeySend { usage, down: false }];
        assert_eq!(set.take_sends(), [&tap(f13)[..], &[KeySend { usage: ctrl, down: true }], &tap(f7)].concat());
        set.press(7, false);
        assert_eq!(set.take_sends(), [KeySend { usage: ctrl, down: false }]);
        for (id, says) in [("LeftFn", "LeftFn can't be sent"), ("KC_F7", "KC_F7 isn't a key id: write F7"), ("PlayPuase", "PlayPuase isn't a key id")] {
            let (_scratch, set) = started("refused", "action('go', 'Go')", &format!("keyboard.send('{id}')"));
            assert!(set.error().is_some_and(|e| e.message.contains(says)), "{id}: {:?}", set.error());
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
        let _ = set.show(vec![shown(7, "go", "#ff0000"), shown(8, "go", "#ff0000")]);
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
        let _ = set.show(vec![labelled("F7")]);
        assert_eq!(set.draw(font).len(), 1);
        set.press(7, true);
        let _ = set.show(vec![labelled("F7")]);
        assert!(set.draw(font).is_empty(), "nothing changed");
        let _ = set.show(vec![labelled("Prev")]);
        assert_eq!(set.draw(font).len(), 1);
        assert_eq!(set.error(), None);
        assert!(shown(7, "go", "#ff0000").goes_on_as(&labelled("Prev")) && !shown(7, "go", "#ff0000").goes_on_as(&shown(8, "go", "#ff0000")));
    }

    #[test]
    fn set_options_reach_on_options_and_key_options_default() {
        let (_scratch, installed) = key_set("options", CONFIG, PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed, no_print());
        let set_options = serde_json::json!({ "pressed_width": 3 }).as_object().unwrap().clone();
        let _ = set.show(vec![ShownKey { slot: 1, on: on(1), id: "play".into(), options: Arc::default(), set_options: Arc::new(set_options), size: (10, 4) }]);
        set.press(1, true);
        assert_eq!(red_columns(&set.draw(font)[0].1), 3, "the set's options, and the key's default colour");
    }

    #[test]
    fn a_key_shown_differently_starts_again_and_unloading_lets_go() {
        let (_scratch, installed) = key_set("again", CONFIG, PLAY);
        let font = crate::built_in_font();
        let mut set = KeySet::start(installed, no_print());
        let _ = set.show(vec![shown(7, "play", "#ff0000"), shown(8, "shift", "#ff0000")]);
        set.draw(font);
        let _ = set.show(vec![shown(7, "play", "#00ff00"), shown(8, "shift", "#ff0000")]);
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
        let mut set = KeySet::start(installed, no_print());
        let _ = set.show(vec![shown(1, "bad", "#ff0000")]);
        set.draw(crate::built_in_font());
        assert!(set.error().is_some_and(|e| e.to_string().starts_with("in bad's on_draw: keyboard.luau:1: no")));
        let (_scratch, installed) = key_set("unknown", CONFIG, PLAY);
        let mut unknown = KeySet::start(installed, no_print());
        let _ = unknown.show(vec![shown(1, "rewind", "#ff0000")]);
        assert!(unknown.error().is_some_and(|e| e.message.contains("no action or visual rewind")));
        let (_scratch, installed) = key_set("undeclared", CONFIG, "script.actions.rewind.on_draw(function() end)");
        assert!(KeySet::start(installed, no_print()).error().is_some_and(|e| e.message.contains("script.actions.rewind isn't an action config.luau declares with action(...) (it declares: play, shift)")));
    }

    const WHITE_SQUARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="#fff"/></svg>"##;

    #[test]
    fn a_designed_key_draws_its_look_tinted() {
        let designed = r##"[{ "id": "replay", "title": "Replay", "look": "icons/replay.svg", "tint": "#ff0000ff" }]"##;
        let (_scratch, installed) = designed_set("designed", None, "-- only designed keys", designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        let declared = declare(&installed.package).unwrap();
        assert_eq!(declared["replay"], DeclaredKey::Visual { title: "Replay".into() });

        let mut set = KeySet::start(installed, no_print());
        let _ = set.show(vec![ShownKey { slot: 2, on: on(2), id: "replay".into(), options: Arc::default(), set_options: Arc::default(), size: (8, 8) }]);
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
        let up = KeySet::draw_alone(installed.clone(), shown(0, "play", "#ff0000"), false, font, no_print(), &mut DroppedOptions::default()).unwrap();
        let down = KeySet::draw_alone(installed, shown(0, "play", "#ff0000"), true, font, no_print(), &mut DroppedOptions::default()).unwrap();
        assert_eq!((red_columns(&up), red_columns(&down)), (5, 10));
    }

    #[test]
    fn each_key_of_a_set_draws_by_its_name() {
        let designed = r##"[{ "id": "replay", "title": "Replay", "look": "icons/replay.svg" }]"##;
        let (_scratch, installed) = designed_set("each", Some(CONFIG), PLAY, designed, &[("icons/replay.svg", WHITE_SQUARE)]);
        let keys = vec![shown(0, "play", "#ff0000"), ShownKey { slot: 1, on: on(1), id: "replay".into(), options: Arc::default(), set_options: Arc::default(), size: (8, 8) }];
        let mut drawn = KeySet::draw_each(installed, keys, crate::built_in_font(), no_print(), &mut DroppedOptions::default()).unwrap();
        drawn.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(drawn.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["play", "replay"]);
        assert_eq!(red_columns(&drawn[0].1), 5);
    }

    #[test]
    fn a_designed_key_needs_its_look_and_an_id_of_its_own() {
        let designed = r#"[{ "id": "gone", "title": "Gone", "look": "icons/gone.svg" }]"#;
        let (_scratch, installed) = designed_set("lookless", None, "-- only designed keys", designed, &[]);
        assert!(KeySet::start(installed, no_print()).error().is_some_and(|e| e.message.contains("isn't one of its resources")));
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
        let mut set = KeySet::start(installed, no_print());
        let _ = set.show(vec![shown(0, "play", "#ff0000")]);
        set.press(0, true);
        assert_eq!(set.take_sends().iter().map(|send| send.down).collect::<Vec<_>>(), [true]);
        set.press(0, false);
        assert!(set.error().is_some_and(|e| e.message.contains("broke")));
        assert_eq!(set.take_sends().iter().map(|send| send.down).collect::<Vec<_>>(), [false]);
        assert_eq!(set.take_sends(), []);
    }
}
