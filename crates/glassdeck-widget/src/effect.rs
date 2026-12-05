//! A scripted key effect: `keyboard.luau` in its own Luau VM, drawing each live press with the same
//! `ui` API as widgets, sprites included, in a box around its key, and hearing its host half on
//! `bridge` and `script.on_options`. The effect renderer turns what it draws into a GPU scene, as it
//! does a widget's.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use fontdue::Font;
use glassdeck_luau::events::{Event, deliver_options, install_events};
use glassdeck_luau::messages::{ScriptMessages, Sent, read_messages};
use glassdeck_luau::{LuaResultExt, PackageResources, Print, ResourceRef, Vm, system_api};
use glassdeck_messages::Half;
use glassdeck_package::ResourceKind;
use mlua::Table;

use crate::draw::{self, Area, Measurer, ResourceCache, SceneCache, Shape};
use crate::instance::contained;
use crate::text::Scrolls;
use crate::ui::Ui;
use crate::vectors::vector;

/// One live press, in the pixels of the box the script draws in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressView {
    /// In the layout's key order, from 0
    pub key: u16,
    /// Where the key is in the box
    pub key_area: Area,
    /// Where the box is on the board, in the pixels of `script.keys`
    pub area: Area,
    /// Seconds since it went down
    pub age: f32,
    /// Seconds since it came up; `None` while it's held
    pub released: Option<f32>,
}

/// What the script drew for a press, and whether it called `press.done()`.
pub struct PressDrawn {
    pub shapes: Vec<Shape>,
    pub done: bool,
}

/// Field order matters: the Lua values drop before the VM that owns them.
pub struct EffectScript {
    draw_press: Event,
    on_options: Event,
    messages: ScriptMessages,
    ui: Ui,
    vm: Vm,
    resources: PackageResources,
    images: ResourceCache,
    scenes: SceneCache,
    scrolls: Scrolls,
    key_radius: f32,
}

impl EffectScript {
    /// `keys`: every key on the board, for `script.keys`, in the pixels presses are drawn in, with
    /// corners `key_radius` round. `messages`: the effect's `bridge.luau`, whose messages to the host are
    /// at most `message_limit` bytes. `print` takes what the script prints, instead of the process's own
    /// output.
    pub fn start(
        source: &str,
        messages: Option<&str>,
        message_limit: Option<usize>,
        resources: PackageResources,
        keys: &[Area],
        key_radius: f32,
        print: Option<Print>,
    ) -> Result<Self> {
        contained(|| {
            let vm = Vm::new()?;
            if let Some(print) = print {
                vm.install_print(print)?;
            }
            vm.lua().globals().set("system", system_api(vm.lua())?).lua_context("installing system")?;
            vm.seal()?;
            glassdeck_luau::install_shared(vm.lua())?;
            vm.lua().globals().set("path", crate::path::path_api(vm.lua())?).lua_context("installing path")?;
            let sprites = PackageResources { files: resources.files.clone(), reader: Rc::clone(&resources.reader) };
            vm.lua().globals().set("sprite", crate::sprite::sprite_api(vm.lua(), sprites)?).lua_context("installing sprite")?;
            let (draw_press, on_options) = (Event::new("draw_press"), Event::new("options"));
            let api = vm.lua().create_table().lua_context("creating script")?;
            install_events(vm.lua(), &api, &[&draw_press, &on_options])?;
            api.raw_set("keys", key_list(&vm, keys, key_radius)?).lua_context("creating script.keys")?;
            vm.install_resources(&api, ResourceKind::Keyboard, &[], &resources)?;
            vm.lua().globals().set("script", api).lua_context("injecting script")?;
            let messages = ScriptMessages::install(vm.lua(), read_messages(messages)?, Half::Keyboard, message_limit)?;
            vm.load::<()>(source, "keyboard.luau")?;
            if draw_press.callback().is_none() {
                bail!("a key effect's keyboard.luau must register a function with script.on_draw_press");
            }
            let ui = Ui::new(1, 1);
            Ok(Self {
                draw_press,
                on_options,
                messages,
                ui,
                vm,
                resources,
                images: ResourceCache::new(),
                scenes: SceneCache::default(),
                scrolls: Scrolls::default(),
                key_radius,
            })
        })
    }

    /// The options from the host half, to `script.on_options` if the script registered one.
    pub fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        contained(|| deliver_options(&self.vm, &self.on_options, payload).map(drop))
    }

    /// A message from the host half, to its `bridge.on_<message>` callback.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        contained(|| self.messages.deliver(&self.vm, message, payload))
    }

    /// What the script sent its host half since the last call.
    pub fn take_messages(&self) -> Vec<Sent> {
        self.messages.take_sent()
    }

    /// Runs `script.on_draw_press` for `press` in a box `size` pixels big, and makes its scene.
    pub fn draw_press(&mut self, press: &PressView, size: (u32, u32), font: &Font) -> Result<PressDrawn> {
        let callback = self.draw_press.callback().context("script.on_draw_press was never called")?;
        let reader = Rc::clone(&self.resources.reader);
        let read = move |resource: &ResourceRef| match resource {
            ResourceRef::Packaged(packaged) => reader(packaged).map(Some),
            ResourceRef::Live(_) => Ok(None),
        };
        let done = Rc::new(Cell::new(false));
        contained(|| {
            let table = press_table(&self.vm, press, self.key_radius, Rc::clone(&done))?;
            self.ui.resize(size.0, size.1);
            self.ui.begin_draw();
            let commands = self.vm.call::<()>(&callback, (self.ui.clone(), table)).context("in script.on_draw_press").and_then(|()| {
                let mut measure = Measurer { font, images: &mut self.images, read: &read };
                self.ui.finish_draw(&mut measure, &|draw, size| self.vm.call::<()>(draw, size))
            });
            self.ui.end_draw();
            let shapes = draw::scene(&commands?, font, &mut self.images, &mut self.scenes, &read, &mut self.scrolls, Instant::now())?;
            Ok(PressDrawn { shapes, done: done.get() })
        })
    }
}

/// The `press` a script's `draw_press` gets.
fn press_table(vm: &Vm, press: &PressView, key_radius: f32, done: Rc<Cell<bool>>) -> Result<Table> {
    let lua = vm.lua();
    let table = lua.create_table().lua_context("creating press")?;
    table.raw_set("key", key_table(vm, usize::from(press.key), press.key_area, key_radius)?).lua_context("filling press")?;
    table.raw_set("area", area_table(vm, press.area)?).lua_context("filling press")?;
    table.raw_set("age", press.age).lua_context("filling press")?;
    table.raw_set("released", press.released).lua_context("filling press")?;
    let finish = lua
        .create_function(move |_, ()| {
            done.set(true);
            Ok(())
        })
        .lua_context("creating press.done")?;
    table.raw_set("done", finish).lua_context("filling press")?;
    Ok(table)
}

/// `script.keys`: every key on the board.
fn key_list(vm: &Vm, keys: &[Area], radius: f32) -> Result<Table> {
    let list = vm.lua().create_table().lua_context("creating script.keys")?;
    for (index, &area) in keys.iter().enumerate() {
        list.raw_set(index + 1, key_table(vm, index, area, radius)?).lua_context("filling script.keys")?;
    }
    Ok(list)
}

/// A key as scripts see it: its centre and size, as shader effects have them. Keys count from 1 there,
/// as Lua does.
fn key_table(vm: &Vm, index: usize, Area { x, y, w, h }: Area, radius: f32) -> Result<Table> {
    let key = vm.lua().create_table().lua_context("creating a key")?;
    key.raw_set("index", index + 1).lua_context("filling a key")?;
    key.raw_set("center", vector((x + w / 2.0, y + h / 2.0))).lua_context("filling a key")?;
    key.raw_set("size", vector((w, h))).lua_context("filling a key")?;
    key.raw_set("radius", radius).lua_context("filling a key")?;
    Ok(key)
}

/// An area as scripts see it: its top-left and size.
fn area_table(vm: &Vm, Area { x, y, w, h }: Area) -> Result<Table> {
    let table = vm.lua().create_table().lua_context("creating an area")?;
    table.raw_set("offset", vector((x, y))).lua_context("filling an area")?;
    table.raw_set("size", vector((w, h))).lua_context("filling an area")?;
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_package::{Resource, ResourceName};

    fn font() -> Font {
        crate::load_font(None).unwrap()
    }

    /// A PNG of two 8x8 cells, red then blue.
    fn two_cells() -> Vec<u8> {
        let mut sheet = resvg::tiny_skia::Pixmap::new(16, 8).unwrap();
        for (at, pixel) in sheet.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let rgba = if at % 16 < 8 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
            pixel.copy_from_slice(&rgba);
        }
        sheet.encode_png().unwrap()
    }

    fn resources() -> PackageResources {
        let sheet = two_cells();
        let named = |name: &str| Resource { kind: ResourceKind::Keyboard, name: ResourceName::parse(name).unwrap() };
        let files = vec![named("cells.sprite.json"), named("cells.sprite.1.png")];
        let json = br#"{ "cell": { "w": 8, "h": 8 }, "cells": 2 }"#.to_vec();
        PackageResources { files, reader: Rc::new(move |r| Ok(if r.name.as_str().ends_with(".json") { json.clone() } else { sheet.clone() })) }
    }

    const KEYS: [Area; 2] = [Area { x: 0.0, y: 100.0, w: 50.0, h: 50.0 }, Area { x: 60.0, y: 0.0, w: 50.0, h: 50.0 }];

    fn press(age: f32, released: Option<f32>) -> PressView {
        let area = Area { x: 100.0, y: 100.0, w: 80.0, h: 80.0 };
        PressView { key: 4, key_area: Area { x: 20.0, y: 20.0, w: 40.0, h: 40.0 }, area, age, released }
    }

    #[test]
    fn each_press_draws_its_sprite_cell_in_its_box() {
        let script = r#"
            local cells = sprite.manual(script.resources.cells)
            script.on_draw_press(function(ui, press)
                assert(press.key.index == 5 and press.key.size == vector.create(40, 40) and press.key.center == vector.create(40, 40))
                local cell = if press.released then 2 else 1
                ui:sprite(cells, { frame = cell, offset = press.key.center, pivot = 0.5, size = press.key.size })
                if press.age > 1 then press.done() end
            end)
        "#;
        let mut effect = EffectScript::start(script, None, None, resources(), &KEYS, 6.5, None).unwrap();
        let held = effect.draw_press(&press(0.1, None), (80, 80), &font()).unwrap();
        let [Shape::Bitmap { area, part: Some(part), .. }] = held.shapes.as_slice() else { panic!("one sprite cell, not {:?}", held.shapes) };
        assert_eq!(*area, Area { x: 20.0, y: 20.0, w: 40.0, h: 40.0 });
        assert_eq!(part.x, 1, "the first cell, inside its padding");
        assert!(!held.done);
        let released = effect.draw_press(&press(0.5, Some(0.2)), (80, 80), &font()).unwrap();
        let [Shape::Bitmap { part: Some(part), .. }] = released.shapes.as_slice() else { panic!("one sprite cell") };
        assert_eq!(part.x, 11, "the second cell");
        assert!(effect.draw_press(&press(1.5, Some(1.0)), (80, 80), &font()).unwrap().done);
    }

    #[test]
    fn scripts_see_every_key_and_where_they_draw() {
        let script = r##"
            assert(#script.keys == 2 and script.keys[2].index == 2 and script.keys[2].center == vector.create(85, 25) and script.keys[1].radius == 6.5)
            script.on_draw_press(function(ui, press)
                assert(press.area.offset == vector.create(100, 100) and press.area.size.x == 80 and press.key.radius == 6.5)
                local neighbour = script.keys[2]
                ui:rect({ offset = neighbour.center - press.area.offset, pivot = 0.5, size = neighbour.size, fill = color.hex("#ffffff") })
            end)
        "##;
        let mut effect = EffectScript::start(script, None, None, resources(), &KEYS, 6.5, None).unwrap();
        let drawn = effect.draw_press(&press(0.1, None), (80, 80), &font()).unwrap();
        let [Shape::Rect { area, .. }] = drawn.shapes.as_slice() else { panic!("one rect, not {:?}", drawn.shapes) };
        assert_eq!((area.x, area.y), (-40.0, -100.0), "the second key, placed from the press's area");
    }

    #[test]
    fn an_effect_has_to_draw_presses() {
        let error = EffectScript::start("script.on_draw(function() end)", None, None, resources(), &KEYS, 6.5, None).err().expect("refused");
        assert!(format!("{error:#}").contains("draw"), "{error:#}");
        let error = EffectScript::start("local x = 1", None, None, resources(), &KEYS, 6.5, None).err().expect("refused");
        assert!(format!("{error:#}").contains("script.on_draw_press"), "{error:#}");
    }

    #[test]
    fn an_effect_sends_its_host_half_what_bridge_luau_declares_and_hears_only_those() {
        let script = "script.on_draw_press(function(ui, press) host.bridge.tapped({ key = press.key.index }) end)";
        let bridge = "export type level = KeyboardState<{ value: number }>\nexport type tapped = HostEvent<{ key: number }>\n";
        let mut effect = EffectScript::start(script, Some(bridge), Some(64), resources(), &KEYS, 6.5, None).unwrap();
        effect.draw_press(&press(0.1, None), (80, 80), &font()).unwrap();
        let sent = effect.take_messages();
        assert_eq!(sent.iter().map(|sent| sent.message).collect::<Vec<_>>(), [1], "tapped, the second message");
        assert!(effect.take_messages().is_empty(), "each message is taken once");
        assert!(effect.deliver_message(9, &[]).is_err(), "there's no message 9");
    }

    #[test]
    fn a_script_error_comes_back_as_an_error() {
        let mut effect = EffectScript::start("script.on_draw_press(function() error('broken') end)", None, None, resources(), &KEYS, 6.5, None).unwrap();
        let error = effect.draw_press(&press(0.0, None), (80, 80), &font()).err().expect("an error");
        assert!(format!("{error:#}").contains("broken"), "{error:#}");
    }
}
