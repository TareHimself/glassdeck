//! The Luau core both module hosts share: VM setup, the hang guard, timers, the `bridge` between a
//! package's halves, and the plain-data encoding the keyboard half's options go in.

pub mod color;
pub mod events;
pub mod failed_reading;
mod host_time;
mod locale;
pub mod json;
pub mod keyboard;
pub mod messages;
pub mod options;
pub mod placement;
mod shared;
pub mod standard;
mod system;
mod resource;
mod script_error;
pub mod waiting;

pub use host_time::{HostTime, set_host_time};
pub use locale::{LOCALE_VARIABLE, Locale, Temperature, current_locale, set_locale, take_locale_from_environment};
pub use script_error::{ScriptError, ScriptErrorKind};
pub use shared::install_shared;
pub use system::system_api;
pub use resource::{LiveName, MAX_LIVE_RESOURCE_BYTES, PackageResources, ResourceReader, ResourceRef, resource_of};

/// Where a script's `print` goes.
pub type Print = std::rc::Rc<dyn Fn(String)>;

/// For a script whose `print` nobody reads.
pub fn no_print() -> Print {
    Rc::new(|_| {})
}

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use glassdeck_platform::thread_cpu_time;

use anyhow::{Context, Result, anyhow, bail, ensure};
use standard::Standard;
use mlua::{FromLuaMulti, Function, IntoLuaMulti, Lua, RegistryKey, Value, VmState};

/// The CPU time any single call into a script may use before it is stopped with an error. Time the
/// thread spends waiting for a busy machine doesn't count.
pub const CALL_LIMIT: Duration = Duration::from_millis(100);
/// Each script's memory. Our widgets use under 1 MB. Going over it is an error in that script.
pub const MEMORY_LIMIT: usize = 64 * 1024 * 1024;

/// Makes the table's missing keys errors, so a misspelt name fails loudly. `unknown` says what's wrong
/// from the key and the names there are.
pub fn strict(lua: &Lua, table: &mlua::Table, names: Vec<String>, unknown: fn(&str, &str) -> String) -> Result<()> {
    let meta = lua.create_table().lua_context("creating a table of names")?;
    let index = lua
        .create_function(move |_, (_, key): (Value, String)| -> mlua::Result<Value> {
            let known = if names.is_empty() { "none".to_owned() } else { names.join(", ") };
            Err(mlua::Error::runtime(unknown(&key, &known)))
        })
        .lua_context("creating a table of names")?;
    meta.set("__index", index).lua_context("creating a table of names")?;
    table.set_metatable(Some(meta)).lua_context("creating a table of names")
}

/// What every function that registers a callback starts with: `script.on_draw`, `bridge.on_tapped`
pub(crate) const ON_PREFIX: &str = "on_";

/// As `strict`, for the names in `table` that start with `prefix`: reading any other name gives nil, as
/// in any table.
fn strict_prefix(lua: &Lua, table: &mlua::Table, prefix: &'static str, names: Vec<String>, unknown: fn(&str, &str) -> String) -> Result<()> {
    let meta = lua.create_table().lua_context("creating a table of names")?;
    let index = lua
        .create_function(move |_, (_, key): (Value, Value)| -> mlua::Result<Value> {
            match &key {
                Value::String(text) if text.to_str()?.starts_with(prefix) => {
                    let known = if names.is_empty() { "none".to_owned() } else { names.join(", ") };
                    Err(mlua::Error::runtime(unknown(&text.to_str()?, &known)))
                }
                _ => Ok(Value::Nil),
            }
        })
        .lua_context("creating a table of names")?;
    meta.set("__index", index).lua_context("creating a table of names")?;
    table.set_metatable(Some(meta)).lua_context("creating a table of names")
}

/// Whether a script's `error` means it's broken, rather than that a call took too long. A slower machine
/// can do that to a sound script.
pub fn is_crash(error: &anyhow::Error) -> bool {
    error.downcast_ref::<ScriptError>().is_none_or(|error| error.kind != ScriptErrorKind::TookTooLong)
}

/// The running call's wall-clock deadline, and the thread's CPU time when it began. Past the deadline,
/// the CPU time it really used decides.
#[derive(Clone, Copy)]
struct Budget {
    deadline: Instant,
    cpu_at_start: Duration,
}

/// The CPU time a call that has used `used` may still use, or `None` once it has used `CALL_LIMIT`.
fn cpu_left(used: Duration) -> Option<Duration> {
    CALL_LIMIT.checked_sub(used).filter(|left| !left.is_zero())
}

/// One module instance's VM. Hosts install their API, then `seal` it before loading the script.
pub struct Vm {
    lua: Lua,
    budget: Rc<Cell<Option<Budget>>>,
    /// Whether the running call has gone over it
    late: Rc<Cell<bool>>,
    timers: Rc<RefCell<Vec<Timer>>>,
    /// Luau's `coroutine.yield`, for `allow_waiting`: scripts don't get it.
    yield_function: Function,
    /// Set by `allow_waiting`: callbacks then run as coroutines that may wait.
    waiting: Option<Rc<waiting::Waiting>>,
}

/// Each script's, as timers never stop by themselves.
const MAX_TIMERS: usize = 64;

struct Timer {
    every: Duration,
    due: Instant,
    callback: RegistryKey,
}

impl Vm {
    pub fn new() -> Result<Self> {
        Self::with(Standard::All)
    }

    pub fn with(standard: Standard) -> Result<Self> {
        let lua = Lua::new();
        let coroutine: mlua::Table = lua.globals().get("coroutine").lua_context("finding coroutine")?;
        let yield_function = coroutine.get("yield").lua_context("finding coroutine.yield")?;
        lua.set_memory_limit(MEMORY_LIMIT).lua_context("limiting the script's memory")?;
        let budget = Rc::new(Cell::new(None::<Budget>));
        let late = Rc::new(Cell::new(false));
        let (watched, found_late) = (Rc::clone(&budget), Rc::clone(&late));
        lua.set_interrupt(move |_| {
            let now = Instant::now();
            let Some(running) = watched.get().filter(|running| now > running.deadline) else { return Ok(VmState::Continue) };
            let used = thread_cpu_time().map_err(|e| mlua::Error::runtime(format!("measuring the script's time: {e:#}")))?.saturating_sub(running.cpu_at_start);
            match cpu_left(used) {
                Some(left) => {
                    watched.set(Some(Budget { deadline: now + left, ..running }));
                    Ok(VmState::Continue)
                }
                None => {
                    found_late.set(true);
                    Err(mlua::Error::runtime(format!("used more than {} ms of CPU time", CALL_LIMIT.as_millis())))
                }
            }
        });
        host_time::install(&lua).lua_context("putting os.time and os.date on the host's time")?;
        standard::replace_slow(&lua)?;
        standard.keep_only(&lua)?;
        Ok(Self { yield_function, lua, budget, late, timers: Rc::new(RefCell::new(Vec::new())), waiting: None })
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// Sends what `print` gets to `print_to`, as Luau would print it: each value through `tostring`,
    /// separated by tabs. Call before `seal`.
    pub fn install_print(&self, print_to: Print) -> Result<()> {
        let print = self
            .lua
            .create_function(move |lua, values: mlua::Variadic<Value>| {
                let tostring: Function = lua.globals().get("tostring")?;
                let parts = values.into_iter().map(|v| tostring.call::<String>(v)).collect::<mlua::Result<Vec<_>>>()?;
                print_to(parts.join("\t"));
                Ok(())
            })
            .lua_context("creating print")?;
        self.lua.globals().set("print", print).lua_context("installing print")
    }

    /// `script.every(seconds, fn)`: calls `fn` every `seconds`.
    pub fn every_function(&self) -> Result<Function> {
        let timers = Rc::clone(&self.timers);
        let every = self.lua.create_function(move |lua, (seconds, callback): (f64, Function)| {
            if !(seconds.is_finite() && seconds > 0.0) {
                return Err(mlua::Error::runtime(format!("every: interval must be a positive number of seconds, got {seconds}")));
            }
            let too_long = || mlua::Error::runtime(format!("every: {seconds} seconds is too long"));
            let every = Duration::try_from_secs_f64(seconds).map_err(|_| too_long())?;
            let due = Instant::now().checked_add(every).ok_or_else(too_long)?;
            let mut timers = timers.borrow_mut();
            if timers.len() >= MAX_TIMERS {
                return Err(mlua::Error::runtime(format!(
                    "every: a script can have up to {MAX_TIMERS} timers. Each one repeats until the script stops, so start it once"
                )));
            }
            timers.push(Timer { every, due, callback: lua.create_registry_value(callback)? });
            Ok(())
        });
        every.lua_context("creating every")
    }

    /// Makes the globals read-only, so a script can't break the API for itself.
    pub fn seal(&self) -> Result<()> {
        self.lua.sandbox(true).lua_context("sandboxing the VM")
    }

    pub fn load<R: FromLuaMulti>(&self, source: &str, chunk_name: &str) -> Result<R> {
        self.guarded(|| self.lua.load(source).set_name(chunk_name).call(())).map_err(|error| {
            let names_a_file = ScriptError::of(&error).file.is_some();
            if names_a_file { error } else { error.context(format!("running {chunk_name}")) }
        })
    }

    pub fn call<R: FromLuaMulti>(&self, function: &Function, args: impl IntoLuaMulti) -> Result<R> {
        self.guarded(|| function.call(args))
    }

    /// Runs every timer that is due; one that fell far behind skips ahead instead of firing repeatedly.
    pub fn run_due_timers(&self, now: Instant) -> Result<()> {
        let due: Vec<Function> = {
            let mut timers = self.timers.borrow_mut();
            let mut due = Vec::new();
            for timer in timers.iter_mut().filter(|t| t.due <= now) {
                timer.due = (timer.due + timer.every).max(now);
                due.push(self.lua.registry_value(&timer.callback).lua_context("finding a timer")?);
            }
            due
        };
        for callback in due {
            self.run(&callback, ())?;
        }
        Ok(())
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.timers.borrow().iter().map(|t| t.due).min()
    }

    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }

    fn guarded<R>(&self, run: impl FnOnce() -> mlua::Result<R>) -> Result<R> {
        let cpu_at_start = thread_cpu_time().context("measuring the script's time")?;
        self.budget.set(Some(Budget { deadline: Instant::now() + CALL_LIMIT, cpu_at_start }));
        self.late.set(false);
        let result = run();
        self.budget.set(None);
        result.map_err(|e| {
            let error = ScriptError::from(&e);
            if self.late.get() { ScriptError { kind: ScriptErrorKind::TookTooLong, ..error }.into() } else { error.into() }
        })
    }
}

/// mlua's errors aren't `Send`, so they can't become `anyhow` errors directly.
pub trait LuaResultExt<T> {
    fn lua_context(self, what: &str) -> Result<T>;
}

impl<T> LuaResultExt<T> for mlua::Result<T> {
    fn lua_context(self, what: &str) -> Result<T> {
        self.map_err(|e| anyhow!("{what}: {e}"))
    }
}

/// MessagePack extension type for a Luau vector (colours, positions): its four f32s, little-endian.
const VECTOR_EXT: i8 = 1;
/// Deep enough for any real data, shallow enough that a table holding itself fails fast.
pub(crate) const MAX_DEPTH: usize = 32;
/// The most one value may be when it's copied in or out of a script, such as to JSON or a message.
pub(crate) const MAX_COPY_BYTES: usize = 4 * 1024 * 1024;
/// About what a value takes, besides a string's bytes
const VALUE_BYTES: usize = 32;

/// How much more one copy may take. A script's memory limit doesn't limit it, as the copy isn't in the
/// script's memory, and a table held in many places is copied for each.
pub(crate) struct CopyBudget(usize);

impl CopyBudget {
    pub(crate) fn new() -> Self {
        Self(MAX_COPY_BYTES)
    }

    pub(crate) fn spend(&mut self, value: &Value) -> Result<()> {
        let bytes = VALUE_BYTES + if let Value::String(text) = value { text.as_bytes().len() } else { 0 };
        self.0 = self.0.checked_sub(bytes).with_context(|| format!("it's more than {} MB, counting a table every time it's used", MAX_COPY_BYTES >> 20))?;
        Ok(())
    }
}

/// Plain data only: tables, numbers, strings, booleans and vectors. Functions and userdata are refused.
/// A table whose keys are exactly 1 to n goes as an array, any other as a map.
pub fn encode(value: Value) -> Result<Vec<u8>> {
    let data = to_msgpack(&value, 0, &mut CopyBudget::new()).map_err(|e| anyhow!("only plain data can be sent: {e:#}"))?;
    let mut bytes = Vec::new();
    rmpv::encode::write_value(&mut bytes, &data)?;
    Ok(bytes)
}

pub fn decode(lua: &Lua, mut bytes: &[u8]) -> Result<Value> {
    let data = rmpv::decode::read_value(&mut bytes).context("decoding module data")?;
    ensure!(bytes.is_empty(), "module data has {} trailing bytes", bytes.len());
    from_msgpack(lua, &data)
}

fn to_msgpack(value: &Value, depth: usize, budget: &mut CopyBudget) -> Result<rmpv::Value> {
    ensure!(depth < MAX_DEPTH, "tables nest deeper than {MAX_DEPTH}");
    budget.spend(value)?;
    Ok(match value {
        Value::Nil => rmpv::Value::Nil,
        Value::Boolean(b) => rmpv::Value::Boolean(*b),
        Value::Integer(n) => rmpv::Value::from(*n),
        Value::Number(n) => rmpv::Value::F64(*n),
        Value::Vector(v) => {
            let bytes = [v.x(), v.y(), v.z(), v.w()].iter().flat_map(|c| c.to_le_bytes()).collect();
            rmpv::Value::Ext(VECTOR_EXT, bytes)
        }
        Value::String(s) => match s.to_str() {
            Ok(text) => rmpv::Value::String(text.to_owned().into()),
            Err(_) => rmpv::Value::Binary(s.as_bytes().to_vec()),
        },
        Value::Table(table) => {
            let pairs: Vec<(Value, Value)> = table.pairs::<Value, Value>().collect::<mlua::Result<_>>().lua_context("reading a table")?;
            let length = table.raw_len();
            if !pairs.is_empty()
                && pairs.len() == length
                && pairs.iter().all(|(k, _)| matches!(k, Value::Integer(i) if *i >= 1 && *i as usize <= length))
            {
                let mut items = vec![rmpv::Value::Nil; length];
                for (key, value) in &pairs {
                    let Value::Integer(i) = key else { unreachable!("checked above") };
                    items[*i as usize - 1] = to_msgpack(value, depth + 1, budget)?;
                }
                rmpv::Value::Array(items)
            } else {
                rmpv::Value::Map(
                    pairs.iter().map(|(k, v)| Ok((to_msgpack(k, depth + 1, budget)?, to_msgpack(v, depth + 1, budget)?))).collect::<Result<_>>()?,
                )
            }
        }
        other => bail!("a {} can't be sent", other.type_name()),
    })
}

fn from_msgpack(lua: &Lua, data: &rmpv::Value) -> Result<Value> {
    Ok(match data {
        rmpv::Value::Nil => Value::Nil,
        rmpv::Value::Boolean(b) => Value::Boolean(*b),
        rmpv::Value::Integer(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Number(n.as_f64().context("an integer too large to read")?),
        },
        rmpv::Value::F32(n) => Value::Number(f64::from(*n)),
        rmpv::Value::F64(n) => Value::Number(*n),
        rmpv::Value::String(s) => Value::String(lua.create_string(s.as_bytes()).lua_context("reading a string")?),
        rmpv::Value::Binary(b) => Value::String(lua.create_string(b).lua_context("reading a string")?),
        rmpv::Value::Ext(VECTOR_EXT, bytes) if bytes.len() == 16 => {
            let c = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().expect("4 bytes"));
            Value::Vector(mlua::Vector::new(c(0), c(1), c(2), c(3)))
        }
        rmpv::Value::Ext(kind, bytes) => bail!("unknown extension type {kind} ({} bytes)", bytes.len()),
        rmpv::Value::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0).lua_context("reading an array")?;
            for (i, item) in items.iter().enumerate() {
                table.raw_set(i + 1, from_msgpack(lua, item)?).lua_context("reading an array")?;
            }
            Value::Table(table)
        }
        rmpv::Value::Map(pairs) => {
            let table = lua.create_table_with_capacity(0, pairs.len()).lua_context("reading a map")?;
            for (key, value) in pairs {
                table.raw_set(from_msgpack(lua, key)?, from_msgpack(lua, value)?).lua_context("reading a map")?;
            }
            Value::Table(table)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealed() -> Vm {
        let vm = Vm::new().unwrap();
        vm.lua().globals().set("every", vm.every_function().unwrap()).unwrap();
        vm.seal().unwrap();
        vm
    }

    #[test]
    fn plain_data_survives_the_trip() {
        let vm = sealed();
        let sent: Value = vm.load("return { cpu = 42.5, name = 'gpu', bands = { 1, 2, 3 }, on = true }", "t").unwrap();
        let bytes = encode(sent).unwrap();
        let other = sealed();
        let back = decode(other.lua(), &bytes).unwrap();
        other.lua().globals().set("data", back).unwrap();
        let check: bool = other
            .load("return data.cpu == 42.5 and data.name == 'gpu' and #data.bands == 3 and data.bands[3] == 3 and data.on", "t")
            .unwrap();
        assert!(check);
    }

    #[test]
    fn vectors_arrive_as_vectors_and_arrays_as_arrays() {
        let vm = sealed();
        let sent: Value =
            vm.load("return { tint = vector.create(0.25, 0.5, 1, 0.75), bands = { 1, 2, 3 }, sparse = { [2] = 1 } }", "t").unwrap();
        let bytes = encode(sent).unwrap();
        let other = sealed();
        other.lua().globals().set("data", decode(other.lua(), &bytes).unwrap()).unwrap();
        let check: bool = other
            .load("return typeof(data.tint) == 'vector' and data.tint.x == 0.25 and data.tint.z == 1 and #data.bands == 3 and data.sparse[2] == 1 and data.sparse[1] == nil", "t")
            .unwrap();
        assert!(check);
    }

    #[test]
    fn functions_cannot_be_sent() {
        let vm = sealed();
        let sent: Value = vm.load("return { f = function() end }", "t").unwrap();
        assert!(encode(sent).is_err());
    }

    #[test]
    fn an_endless_loop_is_stopped() {
        let vm = sealed();
        let spin: Function = vm.load("return function() while true do end end", "t").unwrap();
        let started = Instant::now();
        let error = vm.call::<()>(&spin, ()).unwrap_err();
        assert!(error.to_string().contains("used more than 100 ms of CPU time"), "{error}");
        assert!(!is_crash(&error) && !is_crash(&error.context("in a callback").context("somewhere")));
        assert!(started.elapsed() < CALL_LIMIT * 5);
        let broken = vm.load::<()>("error('used more than 100 ms of CPU time')", "t").unwrap_err();
        assert!(is_crash(&broken), "its own error, whatever it says");
        assert_eq!(vm.call::<f64>(&vm.load::<Function>("return function() return 1 end", "t").unwrap(), ()).unwrap(), 1.0);
    }

    #[test]
    fn waiting_for_a_busy_machine_isnt_held_against_a_call() {
        let vm = Vm::new().unwrap();
        let stalled = vm.lua().create_function(|_, ()| {
            std::thread::sleep(CALL_LIMIT * 2);
            Ok(())
        });
        vm.lua().globals().set("stalled", stalled.unwrap()).unwrap();
        vm.seal().unwrap();
        let call: Function = vm.load("return function() stalled() local n = 0 for i = 1, 1000 do n += i end return n end", "t").unwrap();
        assert_eq!(vm.call::<f64>(&call, ()).unwrap(), 500_500.0);
    }

    #[test]
    fn a_call_may_use_the_rest_of_its_cpu_time_and_no_more() {
        assert_eq!(cpu_left(Duration::ZERO), Some(CALL_LIMIT));
        assert_eq!(cpu_left(CALL_LIMIT / 4), Some(CALL_LIMIT * 3 / 4));
        assert_eq!(cpu_left(CALL_LIMIT), None);
        assert_eq!(cpu_left(CALL_LIMIT * 2), None);
    }

    #[test]
    fn timers_fire_when_due() {
        let vm = sealed();
        let count: Function = vm.load("local n = 0; every(0.5, function() n += 1 end); return function() return n end", "t").unwrap();
        let start = Instant::now();
        vm.run_due_timers(start).unwrap();
        assert_eq!(vm.call::<f64>(&count, ()).unwrap(), 0.0);
        vm.run_due_timers(start + Duration::from_secs(1)).unwrap();
        assert_eq!(vm.call::<f64>(&count, ()).unwrap(), 1.0);
        assert!(vm.next_timer().unwrap() >= start + Duration::from_secs(1));
    }

    #[test]
    fn a_script_can_only_have_so_many_timers() {
        let vm = sealed();
        vm.load::<()>(&format!("for _ = 1, {MAX_TIMERS} do every(1, function() end) end"), "t").unwrap();
        let error = vm.load::<()>("every(1, function() end)", "t").unwrap_err();
        assert!(format!("{error:#}").contains("up to 64 timers"), "{error:#}");
    }

    #[test]
    fn a_timer_that_starts_itself_again_is_stopped() {
        let vm = sealed();
        vm.load::<()>("local function again() every(1, again) end; again()", "t").unwrap();
        let start = Instant::now();
        let failed = (1..20).find_map(|n| vm.run_due_timers(start + Duration::from_secs(n * 5)).err());
        assert!(format!("{:#}", failed.unwrap()).contains("up to 64 timers"));
    }

    #[test]
    fn a_timers_interval_has_to_fit() {
        let vm = sealed();
        for seconds in ["1e30", "0", "-1", "0/0", "math.huge"] {
            assert!(vm.load::<()>(&format!("every({seconds}, function() end)"), "t").is_err(), "{seconds}");
        }
    }

    #[test]
    fn globals_are_read_only() {
        let vm = sealed();
        assert!(vm.load::<()>("string.format = nil", "t").is_err());
    }
}
