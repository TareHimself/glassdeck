//! The `keyboard.luau` beside a shader, in a canvas or a shader key effect: it holds the state, hears
//! every key on `script.on_key` and the host half on `bridge`, and writes the shader's inputs through the
//! injected `inputs`. Writes are recorded, and the renderer uploads only what changed. It can't send its
//! host half anything, so key presses stay on the keyboard.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_draw::InputValue;
use glassdeck_layout::Variant;
use glassdeck_luau::events::{Event, deliver_options, install_events};
use glassdeck_luau::keyboard::{Keys, install_keyboard_globals, keyboard_script};
use glassdeck_luau::messages::{ScriptMessages, Sending, read_messages};
use glassdeck_luau::{LuaResultExt, Print, Vm};
use glassdeck_messages::Half;
use glassdeck_package::{InputField, InputKind};
use mlua::{Lua, Table, Value};

/// Field order matters: the Lua values drop before the VM that owns them.
pub struct CanvasScript {
    messages: ScriptMessages,
    frame: Table,
    on_frame: Event,
    on_options: Event,
    keys: Keys,
    vm: Vm,
    inputs: Rc<RefCell<Inputs>>,
}

struct Inputs {
    kinds: BTreeMap<String, InputKind>,
    written: BTreeSet<String>,
    changed: BTreeMap<String, InputValue>,
}

impl CanvasScript {
    /// `messages`: the package's `bridge.luau`. `print`: where the script's `print` goes, instead of the
    /// process's own output. `layout` places `script.keys`.
    pub fn load(source: &str, messages: Option<&str>, inputs: &[InputField], print: Option<Print>, layout: Variant) -> Result<Self> {
        let vm = Vm::new()?;
        if let Some(print) = print {
            vm.install_print(print)?;
        }
        install_keyboard_globals(&vm)?;
        vm.seal()?;
        let lua = vm.lua();
        let canvas = keyboard_script(&vm)?;
        let state = Rc::new(RefCell::new(Inputs {
            kinds: inputs.iter().map(|f| (f.name.clone(), f.kind)).collect(),
            written: BTreeSet::new(),
            changed: BTreeMap::new(),
        }));
        let (on_frame, on_options, on_key) = (Event::new("frame"), Event::new("options"), Keys::event());
        install_events(lua, &canvas, &[&on_frame, &on_options, &on_key])?;
        let keys = Keys::install(lua, &canvas, layout, on_key)?;
        let globals = lua.globals();
        globals.set("script", &canvas).lua_context("injecting script")?;
        globals.set("inputs", inputs_table(lua, Rc::clone(&state))?).lua_context("injecting inputs")?;
        let messages = ScriptMessages::install(lua, read_messages(messages)?, Half::Keyboard, Sending::Nothing)?;
        vm.load::<()>(source, "keyboard.luau")?;
        let frame = lua.create_table().lua_context("creating frame")?;
        Ok(Self { messages, frame, on_frame, on_options, keys, vm, inputs: state })
    }

    /// The options from the implicit host (a blank `host.luau`), to `script.on_options` if it registered one.
    pub fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        deliver_options(&self.vm, &self.on_options, payload).map(drop)
    }

    /// A message from the host half, to its `bridge.on_<message>` callback.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        self.messages.deliver(&self.vm, message, payload)
    }

    /// Key `key`, from 0 in the layout's order, went down or came up.
    pub fn deliver_key(&self, key: u16, down: bool) -> Result<()> {
        self.keys.deliver(&self.vm, key, down)
    }

    pub fn run_due_timers(&self, now: Instant) -> Result<()> {
        self.vm.run_due_timers(now).context("in a script.every callback")
    }

    pub fn frame(&self, time: f32, delta: f32, index: u32, now: Instant) -> Result<()> {
        self.vm.run_due_timers(now).context("in a script.every callback")?;
        let Some(on_frame) = self.on_frame.callback() else { return Ok(()) };
        for (key, value) in [("time", f64::from(time)), ("delta", f64::from(delta)), ("index", f64::from(index))] {
            self.frame.raw_set(key, value).lua_context("filling frame")?;
        }
        self.vm.call::<()>(&on_frame, &self.frame).context("in script.on_frame")
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.vm.next_timer()
    }

    /// The inputs written since the last call, each with its latest value.
    pub fn take_changes(&self) -> BTreeMap<String, InputValue> {
        std::mem::take(&mut self.inputs.borrow_mut().changed)
    }

    /// Inputs the script has never written.
    pub fn unwritten(&self) -> Vec<String> {
        let inputs = self.inputs.borrow();
        inputs.kinds.keys().filter(|name| !inputs.written.contains(*name)).cloned().collect()
    }
}

fn inputs_table(lua: &Lua, state: Rc<RefCell<Inputs>>) -> Result<Table> {
    let inputs = lua.create_table().lua_context("creating inputs")?;
    let store = lua.create_table().lua_context("creating inputs")?;
    let metatable = lua.create_table().lua_context("creating inputs")?;
    let written = store.clone();
    let write = lua
        .create_function(move |lua, (_, name, value): (Table, String, Value)| {
            let mut state = state.borrow_mut();
            let kind = *state.kinds.get(&name).ok_or_else(|| mlua::Error::runtime(format!("the shader has no input {name}")))?;
            let converted = convert(&name, kind, &value).map_err(|e| mlua::Error::runtime(format!("{e:#}")))?;
            let kept = match &converted {
                InputValue::Array(values) => Value::Table(frozen_copy(lua, values)?),
                _ => value,
            };
            state.written.insert(name.clone());
            state.changed.insert(name.clone(), converted);
            written.raw_set(name, kept)
        })
        .lua_context("creating inputs")?;
    metatable.raw_set("__newindex", write).lua_context("creating inputs")?;
    metatable.raw_set("__index", store).lua_context("creating inputs")?;
    inputs.set_metatable(Some(metatable)).lua_context("creating inputs")?;
    Ok(inputs)
}

/// What reading an array input gives back: a frozen copy, so a write into it errors instead of
/// silently never reaching the shader.
fn frozen_copy(lua: &Lua, values: &[f32]) -> mlua::Result<Table> {
    let table = lua.create_sequence_from(values.iter().copied())?;
    table.set_readonly(true);
    Ok(table)
}

fn convert(name: &str, kind: InputKind, value: &Value) -> Result<InputValue> {
    Ok(match (kind, value) {
        (InputKind::Float { components: 1 }, _) => InputValue::Float(vec![number(name, value)? as f32]),
        (InputKind::Float { components }, Value::Vector(v)) => {
            let all = [v.x(), v.y(), v.z(), v.w()];
            InputValue::Float(all[..usize::from(components)].to_vec())
        }
        (InputKind::Float { components }, other) => bail!("input {name} takes a vector ({components} wide), not a {}", other.type_name()),
        (InputKind::Uint, _) => {
            let n = number(name, value)?;
            ensure!(n >= 0.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX), "input {name} takes a whole number from 0, not {n}");
            InputValue::Uint(n as u32)
        }
        (InputKind::FloatArray { len }, Value::Table(t)) => {
            let values: Vec<f32> = t
                .sequence_values::<f64>()
                .map(|v| v.map(|v| v as f32))
                .collect::<mlua::Result<_>>()
                .lua_context(&format!("input {name}"))?;
            ensure!(values.len() == len as usize, "input {name} takes {len} numbers, not {}", values.len());
            InputValue::Array(values)
        }
        (InputKind::FloatArray { len }, other) => bail!("input {name} takes a table of {len} numbers, not a {}", other.type_name()),
    })
}

fn number(name: &str, value: &Value) -> Result<f64> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Integer(n) => Ok(*n as f64),
        other => bail!("input {name} takes a number, not a {}", other.type_name()),
    }
}

#[cfg(test)]
mod tests {
    use glassdeck_luau::encode;

    use super::*;

    fn fields() -> Vec<InputField> {
        vec![
            InputField { name: "night".into(), kind: InputKind::Float { components: 3 } },
            InputField { name: "roseAt".into(), kind: InputKind::Float { components: 2 } },
            InputField { name: "bands".into(), kind: InputKind::FloatArray { len: 2 } },
        ]
    }

    const CANVAS: &str = r##"
        inputs.night = color.hex("#ff8000")
        local speed = 0.5
        script.on_options(function(options) speed = options.speed end)
        script.on_frame(function(frame)
            inputs.roseAt = drift(frame.time * speed, vector.create(0.5, 0.3), vector.create(0.1, 0.1), vector.create(1, 1))
        end)
    "##;

    fn payload(source: &str) -> Vec<u8> {
        let vm = Vm::new().unwrap();
        let value: Value = vm.load(source, "data").unwrap();
        encode(value).unwrap()
    }

    #[test]
    fn writes_at_load_and_per_frame_are_recorded_and_data_changes_state() {
        let script = CanvasScript::load(CANVAS, None, &fields(), None, Variant::Ansi).unwrap();
        let changes = script.take_changes();
        let InputValue::Float(night) = &changes["night"] else { panic!("{changes:?}") };
        assert!((night[0] - 1.0).abs() < 1e-6 && (night[1] - 128.0 / 255.0).abs() < 1e-6 && night[2] == 0.0);

        script.frame(0.0, 0.0, 0, Instant::now()).unwrap();
        assert_eq!(script.take_changes()["roseAt"], InputValue::Float(vec![0.5, 0.4]));
        script.deliver_options(&payload("return { speed = 2 }")).unwrap();
        script.frame(std::f32::consts::FRAC_PI_4, 0.0, 1, Instant::now()).unwrap();
        let InputValue::Float(at) = &script.take_changes()["roseAt"] else { panic!() };
        assert!((at[0] - 0.6).abs() < 1e-5, "speed 2 moved it a quarter turn: {at:?}");
        assert_eq!(script.unwritten(), ["bands"]);
    }

    #[test]
    fn wrong_names_and_types_are_errors_naming_the_input() {
        let script = CanvasScript::load("script.on_frame(function() inputs.nite = vector.create(1, 2, 3) end)", None, &fields(), None, Variant::Ansi).unwrap();
        assert!(format!("{:#}", script.frame(0.0, 0.0, 0, Instant::now()).unwrap_err()).contains("the shader has no input nite"));
        let script = CanvasScript::load("script.on_frame(function() inputs.night = 3 end)", None, &fields(), None, Variant::Ansi).unwrap();
        assert!(format!("{:#}", script.frame(0.0, 0.0, 0, Instant::now()).unwrap_err()).contains("input night takes a vector"));
        let script = CanvasScript::load("script.on_frame(function() inputs.bands = { 1 } end)", None, &fields(), None, Variant::Ansi).unwrap();
        assert!(format!("{:#}", script.frame(0.0, 0.0, 0, Instant::now()).unwrap_err()).contains("takes 2 numbers, not 1"));
    }

    #[test]
    fn an_array_input_reads_back_frozen_so_writes_into_it_error() {
        let script = CanvasScript::load("inputs.bands = { 1, 2 } inputs.bands[1] = 5", None, &fields(), None, Variant::Ansi);
        assert!(format!("{:#}", script.err().unwrap()).contains("readonly"));
        let script = CanvasScript::load("local b = { 1, 2 } inputs.bands = b b[1] = 5 inputs.bands = inputs.bands", None, &fields(), None, Variant::Ansi).unwrap();
        assert_eq!(script.take_changes()["bands"], InputValue::Array(vec![1.0, 2.0]));
    }

    #[test]
    fn a_script_without_callbacks_does_nothing_later() {
        let script = CanvasScript::load("inputs.night = color.hex('#000')", None, &fields(), None, Variant::Ansi).unwrap();
        script.take_changes();
        script.frame(1.0, 0.1, 1, Instant::now()).unwrap();
        script.deliver_options(&payload("return { a = 1 }")).unwrap();
        assert!(script.take_changes().is_empty());
    }

    #[test]
    fn a_shader_script_has_timers() {
        let source = "local ticks = 0 script.every(1, function() ticks += 1 inputs.night = vector.create(ticks, 0, 0) end)";
        let canvas = CanvasScript::load(source, None, &fields(), None, Variant::Ansi).unwrap();
        let started = Instant::now();
        canvas.frame(0.0, 0.0, 0, started).unwrap();
        assert!(canvas.take_changes().is_empty());
        assert!(canvas.next_timer().is_some_and(|due| due > started));
        canvas.frame(2.0, 2.0, 1, started + std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(canvas.take_changes()["night"], InputValue::Float(vec![1.0, 0.0, 0.0]));
    }

    #[test]
    fn a_shader_script_hears_keys_in_panel_pixels_and_can_write_inputs_from_them() {
        let source = "script.on_key(function(key, down) if down then inputs.night = vector.create(key.index, key.center.x, #script.keys) end end)";
        let script = CanvasScript::load(source, None, &fields(), None, Variant::Ansi).unwrap();
        script.deliver_key(0, false).unwrap();
        assert!(script.take_changes().is_empty());
        script.deliver_key(0, true).unwrap();
        let layout = glassdeck_layout::Layout::new(Variant::Ansi);
        let escape = layout.keys[0];
        let expected = vec![1.0, escape.x + escape.width / 2.0, layout.keys.len() as f32];
        assert_eq!(script.take_changes()["night"], InputValue::Float(expected));
        assert!(format!("{:#}", script.deliver_key(500, true).unwrap_err()).contains("500"));
    }

    #[test]
    fn a_shader_script_sends_its_host_half_nothing() {
        let messages = "export type tapped = HostEvent<{ key: number }>";
        let started = CanvasScript::load("", Some(messages), &fields(), None, Variant::Ansi);
        assert!(format!("{:#}", started.err().unwrap()).contains("stay on the keyboard"));
        let script = CanvasScript::load("assert(host == nil, 'a canvas has host')", None, &fields(), None, Variant::Ansi);
        script.unwrap();
    }

    #[test]
    fn callbacks_are_registered_once_with_a_function() {
        assert!(CanvasScript::load("script.on_frame(3)", None, &fields(), None, Variant::Ansi).is_err());
        let twice = CanvasScript::load("script.on_frame(function() end) script.on_frame(function() end)", None, &fields(), None, Variant::Ansi);
        assert!(format!("{:#}", twice.err().unwrap()).contains("script.on_frame was already called"));
    }

    #[test]
    fn colours_come_from_every_form() {
        let script = CanvasScript::load("inputs.night = color.rgb(255, 0, 0)", None, &fields(), None, Variant::Ansi).unwrap();
        assert_eq!(script.take_changes()["night"], InputValue::Float(vec![1.0, 0.0, 0.0]));
    }
}
