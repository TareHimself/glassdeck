//! `system`: the machine a script runs on. In `host.luau` that's the PC; in a widget's `keyboard.luau`
//! on the keyboard, the keyboard. One reader per thread, since usage and rates are measured between reads.

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Context, Result};
use glassdeck_platform::{Battery, Cpu, Disk, Gpu, Info, LocalMachine, Machine, Memory, Rates, Sensor};
use mlua::{IntoLua, Lua, Table, Value};

use crate::failed_reading::FailedReadings;
use crate::{LuaResultExt, Print};

thread_local! {
    static MACHINE: RefCell<Option<LocalMachine>> = const { RefCell::new(None) };
}

type Read = fn(&Lua, &mut LocalMachine, &FailedReadings) -> mlua::Result<Value>;

const CALLS: [(&str, Read); 10] = [
    ("cpu", |lua, machine, _| cpu(lua, &machine.cpu())),
    ("memory", |lua, machine, _| memory(lua, machine.memory())),
    ("uptime", |_, machine, _| Ok(Value::Number(machine.uptime().map_err(runtime)?.as_secs_f64()))),
    ("disks", |lua, machine, _| disks(lua, &machine.disks())),
    ("network", |lua, machine, _| rates(lua, machine.network())),
    ("gpu", |lua, machine, failed| failed.value("system.gpu", machine.gpu()).map_or(Ok(Value::Nil), |reading| gpu(lua, reading))),
    ("battery", |lua, machine, _| machine.battery().map_or(Ok(Value::Nil), |reading| battery(lua, reading))),
    ("temperatures", |lua, machine, _| temperatures(lua, &machine.temperatures())),
    ("info", |lua, machine, _| info(lua, &machine.info().map_err(runtime)?)),
    ("focused_app", |lua, machine, _| machine.focused_app().map_err(runtime)?.map_or(Ok(Value::Nil), |app| app.into_lua(lua))),
];

/// `system.cpu()`, `system.memory()` and the rest. Reading the machine starts here, as starting is slow
/// on Windows and shouldn't count against a script's time limit.
/// `print` hears why a reading is nil.
pub fn system_api(lua: &Lua, print: Print) -> Result<Table> {
    MACHINE.with_borrow_mut(|machine| -> Result<()> {
        if machine.is_none() {
            *machine = Some(LocalMachine::new().context("reading this machine")?);
        }
        Ok(())
    })?;
    let api = lua.create_table().lua_context("creating system")?;
    let failed = Rc::new(FailedReadings::new(print));
    for (name, read) in CALLS {
        let failed = Rc::clone(&failed);
        let call = lua.create_function(move |lua, ()| MACHINE.with_borrow_mut(|machine| read(lua, machine.as_mut().expect("started by system_api"), &failed)));
        api.set(name, call.lua_context(&format!("creating system.{name}"))?).lua_context(&format!("installing system.{name}"))?;
    }
    crate::strict(lua, &api, CALLS.iter().map(|(name, _)| (*name).to_owned()).collect(), |name, known| format!("system has no {name}; it has {known}"))?;
    Ok(api)
}

fn runtime(e: anyhow::Error) -> mlua::Error {
    mlua::Error::runtime(format!("{e:#}"))
}

fn record(lua: &Lua, fields: Vec<(&str, Value)>) -> mlua::Result<Value> {
    let table = lua.create_table()?;
    for (name, value) in fields {
        table.set(name, value)?;
    }
    Ok(Value::Table(table))
}

fn list<T>(lua: &Lua, items: &[T], each: impl Fn(&Lua, &T) -> mlua::Result<Value>) -> mlua::Result<Value> {
    let table = lua.create_table()?;
    for item in items {
        table.push(each(lua, item)?)?;
    }
    Ok(Value::Table(table))
}

fn number(n: f64) -> Value {
    Value::Number(n)
}

fn bytes(n: u64) -> Value {
    Value::Number(n as f64)
}

fn optional(n: Option<f64>) -> Value {
    n.map_or(Value::Nil, Value::Number)
}

fn cpu(lua: &Lua, cpu: &Cpu) -> mlua::Result<Value> {
    let per_core = lua.create_sequence_from(cpu.per_core.iter().copied())?;
    record(
        lua,
        vec![
            ("name", cpu.name.as_str().into_lua(lua)?),
            ("cores", number(cpu.cores as f64)),
            ("percent", number(cpu.percent)),
            ("per_core", Value::Table(per_core)),
        ],
    )
}

fn memory(lua: &Lua, memory: Memory) -> mlua::Result<Value> {
    let percent = if memory.total == 0 { 0.0 } else { memory.used as f64 * 100.0 / memory.total as f64 };
    record(lua, vec![("used", bytes(memory.used)), ("available", bytes(memory.available)), ("total", bytes(memory.total)), ("percent", number(percent))])
}

fn disks(lua: &Lua, disks: &[Disk]) -> mlua::Result<Value> {
    list(lua, disks, |lua, disk| record(lua, vec![("name", disk.name.as_str().into_lua(lua)?), ("used", bytes(disk.used)), ("total", bytes(disk.total))]))
}

fn rates(lua: &Lua, rates: Rates) -> mlua::Result<Value> {
    record(lua, vec![("down", number(rates.down)), ("up", number(rates.up))])
}

fn gpu(lua: &Lua, gpu: Gpu) -> mlua::Result<Value> {
    record(
        lua,
        vec![
            ("name", gpu.name.as_deref().map_or(Ok(Value::Nil), |name| name.into_lua(lua))?),
            ("percent", optional(gpu.percent)),
            ("clock_mhz", optional(gpu.clock_mhz)),
            ("memory_used", optional(gpu.memory_used.map(|n| n as f64))),
            ("memory_total", optional(gpu.memory_total.map(|n| n as f64))),
        ],
    )
}

fn battery(lua: &Lua, battery: Battery) -> mlua::Result<Value> {
    record(lua, vec![("percent", number(battery.percent)), ("charging", Value::Boolean(battery.charging)), ("minutes_left", optional(battery.minutes_left))])
}

fn temperatures(lua: &Lua, sensors: &[Sensor]) -> mlua::Result<Value> {
    list(lua, sensors, |lua, sensor| record(lua, vec![("name", sensor.name.as_str().into_lua(lua)?), ("celsius", number(sensor.celsius))]))
}

fn info(lua: &Lua, info: &Info) -> mlua::Result<Value> {
    record(lua, vec![("os", info.os.as_str().into_lua(lua)?), ("version", info.version.as_str().into_lua(lua)?), ("name", info.name.as_str().into_lua(lua)?)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    fn check(vm: &Vm, name: &str, value: Value, test: &str) {
        vm.lua().globals().set(name, value).unwrap();
        vm.load::<()>(test, "t").unwrap_or_else(|e| panic!("{test}: {e:#}"));
    }

    #[test]
    fn readings_become_the_tables_scripts_see() {
        let vm = Vm::new().unwrap();
        let lua = vm.lua();
        let reading = Cpu { name: "Ryzen".into(), cores: 2, percent: 30.0, per_core: vec![20.0, 40.0] };
        check(&vm, "c", cpu(lua, &reading).unwrap(), "assert(c.name == 'Ryzen' and c.cores == 2 and c.percent == 30 and #c.per_core == 2 and c.per_core[2] == 40)");
        let ram = Memory { used: 3 << 30, available: 1 << 30, total: 4 << 30 };
        check(&vm, "m", memory(lua, ram).unwrap(), "assert(m.used == 3 * 2^30 and m.total == 4 * 2^30 and m.percent == 75)");
        check(&vm, "z", memory(lua, Memory { used: 0, available: 0, total: 0 }).unwrap(), "assert(z.percent == 0)");
        let drives = [Disk { name: "C:".into(), used: 10, total: 100 }];
        check(&vm, "d", disks(lua, &drives).unwrap(), "assert(#d == 1 and d[1].name == 'C:' and d[1].used == 10 and d[1].total == 100)");
        check(&vm, "n", rates(lua, Rates { down: 1024.0, up: 5.0 }).unwrap(), "assert(n.down == 1024 and n.up == 5)");
        let card = Gpu { name: Some("Radeon".into()), percent: Some(7.0), clock_mhz: None, memory_used: Some(5), memory_total: Some(16) };
        check(&vm, "g", gpu(lua, card).unwrap(), "assert(g.name == 'Radeon' and g.percent == 7 and g.clock_mhz == nil and g.memory_used == 5 and g.memory_total == 16)");
        check(&vm, "b", battery(lua, Battery { percent: 80.0, charging: true, minutes_left: None }).unwrap(), "assert(b.percent == 80 and b.charging and b.minutes_left == nil)");
        check(&vm, "t", temperatures(lua, &[Sensor { name: "soc".into(), celsius: 45.0 }]).unwrap(), "assert(#t == 1 and t[1].name == 'soc' and t[1].celsius == 45)");
        check(&vm, "i", info(lua, &Info { os: "Linux".into(), version: "6.1".into(), name: "keyboard".into() }).unwrap(), "assert(i.os == 'Linux' and i.version == '6.1' and i.name == 'keyboard')");
    }

    #[test]
    fn every_call_answers_on_this_machine() {
        let vm = Vm::new().unwrap();
        vm.lua().globals().set("system", system_api(vm.lua(), crate::no_print()).unwrap()).unwrap();
        vm.seal().unwrap();
        let (cpu, memory, uptime, cores): (f64, f64, f64, f64) =
            vm.load("return system.cpu().percent, system.memory().percent, system.uptime(), system.cpu().cores", "t").unwrap();
        assert!((0.0..=100.0).contains(&cpu) && (0.0..=100.0).contains(&memory) && uptime > 0.0 && cores >= 1.0, "{cpu} {memory} {uptime} {cores}");
        vm.load::<()>("system.disks(); system.network(); system.gpu(); system.battery(); system.temperatures(); assert(#system.info().os > 0)", "t").unwrap();
        let old = format!("{:#}", vm.load::<()>("system.cpu_percent()", "t").unwrap_err());
        assert!(old.contains("system has no cpu_percent; it has cpu, memory, uptime"), "{old}");
    }
}
