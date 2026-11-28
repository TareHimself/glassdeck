//! `system`: the machine a script runs on. In `host.luau` that's the PC; in a widget's `keyboard.luau`
//! on the keyboard, the keyboard. One stats reader per thread, since CPU use is measured between reads.

use std::cell::RefCell;

use anyhow::Result;
use mlua::{Lua, Table};
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

use crate::LuaResultExt;

thread_local! {
    static SYSTEM: RefCell<System> = RefCell::new(System::new_with_specifics(
        RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing().with_usage()).with_memory(MemoryRefreshKind::nothing().with_ram()),
    ).expect("system stats are readable"));
}

/// `system.cpu_percent()`, `system.memory_percent()` and `system.temperature()`.
pub fn system_api(lua: &Lua) -> Result<Table> {
    // Making the reader is slow on Windows; done here, it never counts against a script's time limit
    SYSTEM.with(|_| ());
    let api = lua.create_table().lua_context("creating system")?;
    let cpu_percent = lua.create_function(|_, ()| {
        Ok(SYSTEM.with_borrow_mut(|system| {
            system.refresh_cpu_usage();
            f64::from(system.global_cpu_usage())
        }))
    });
    api.set("cpu_percent", cpu_percent.lua_context("creating cpu_percent")?).lua_context("installing cpu_percent")?;
    let memory_percent = lua.create_function(|_, ()| {
        Ok(SYSTEM.with_borrow_mut(|system| {
            system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            system.used_memory() as f64 * 100.0 / system.total_memory().max(1) as f64
        }))
    });
    api.set("memory_percent", memory_percent.lua_context("creating memory_percent")?).lua_context("installing memory_percent")?;
    let temperature = lua.create_function(|_, ()| Ok(hottest_sensor()));
    api.set("temperature", temperature.lua_context("creating temperature")?).lua_context("installing temperature")?;
    Ok(api)
}

/// The hottest thermal zone in °C, which on the keyboard is the chip or its GPU.
#[cfg(target_os = "linux")]
fn hottest_sensor() -> Option<f64> {
    let zones = std::fs::read_dir("/sys/class/thermal").ok()?;
    zones
        .filter_map(|zone| std::fs::read_to_string(zone.ok()?.path().join("temp")).ok())
        .filter_map(|millidegrees| millidegrees.trim().parse::<f64>().ok())
        .map(|millidegrees| millidegrees / 1000.0)
        .reduce(f64::max)
}

/// Windows only reports temperatures to programs running as administrator, so there is none here.
#[cfg(not(target_os = "linux"))]
fn hottest_sensor() -> Option<f64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    #[test]
    fn reports_percentages_and_maybe_a_temperature() {
        let vm = Vm::new().unwrap();
        vm.lua().globals().set("system", system_api(vm.lua()).unwrap()).unwrap();
        vm.seal().unwrap();
        let (cpu, memory, temperature): (f64, f64, Option<f64>) =
            vm.load("return system.cpu_percent(), system.memory_percent(), system.temperature()", "t").unwrap();
        assert!((0.0..=100.0).contains(&cpu) && (0.0..=100.0).contains(&memory), "{cpu} {memory}");
        assert!(temperature.is_none_or(|t| (-40.0..150.0).contains(&t)), "{temperature:?}");
    }
}
