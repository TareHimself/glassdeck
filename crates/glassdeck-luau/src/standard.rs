//! Which of Luau's own globals scripts get, and their types. Everything else is removed, so nothing
//! comes with a new Luau unless it's added here. A few are replaced, as Luau's can't be stopped at
//! `CALL_LIMIT`: they're C code that never checks the time.

use std::collections::BTreeSet;
use std::fmt::Write;

use anyhow::{Context, Result, ensure};
use memchr::memmem;
use mlua::chunk::Compiler;
use mlua::{Function, Lua, LuaString, Table, Value};

use crate::LuaResultExt;

/// Globals whose fields change while a script runs. Luau reads other globals' fields only once, as it loads
/// the script.
const CHANGING: [&str; 2] = ["locale", "sublayers"];

pub const FUNCTIONS: &[&str] = &["assert", "error", "ipairs", "next", "pairs", "pcall", "print", "select", "tonumber", "tostring", "type", "typeof"];

const LIBRARIES: &[(&str, &[&str])] = &[
    (
        "bit32",
        &[
            "arshift", "band", "bnot", "bor", "btest", "bxor", "byteswap", "countlz", "countrz", "extract", "lrotate", "lshift", "replace",
            "rrotate", "rshift",
        ],
    ),
    (
        "math",
        &[
            "abs", "acos", "asin", "atan", "atan2", "ceil", "clamp", "cos", "cosh", "deg", "e", "exp", "floor", "fmod", "frexp", "huge",
            "isfinite", "isinf", "isnan", "ldexp", "lerp", "log", "log10", "map", "max", "min", "modf", "nan", "noise", "phi", "pi", "pow",
            "rad", "random", "randomseed", "round", "sign", "sin", "sinh", "sqrt", "sqrt2", "tan", "tanh", "tau",
        ],
    ),
    ("os", &["clock", "date", "time"]),
    ("string", &["byte", "char", "find", "format", "gmatch", "gsub", "len", "lower", "match", "rep", "reverse", "split", "sub", "upper"]),
    (
        "table",
        &["clear", "clone", "concat", "create", "find", "freeze", "insert", "isfrozen", "move", "pack", "remove", "sort", "unpack"],
    ),
    ("utf8", &["char", "charpattern", "codepoint", "codes", "len", "offset"]),
    (
        "vector",
        &[
            "abs", "angle", "ceil", "clamp", "create", "cross", "dot", "floor", "lerp", "magnitude", "max", "min", "normalize", "one",
            "sign", "zero",
        ],
    ),
];

/// Luau's other globals, so the types can say they're not there.
pub const REMOVED: &[&str] = &[
    "_G", "_VERSION", "buffer", "collectgarbage", "coroutine", "debug", "gcinfo", "getfenv", "getmetatable", "loadstring", "newproxy",
    "rawequal", "rawget", "rawlen", "rawset", "require", "setfenv", "setmetatable", "unpack", "xpcall",
];

/// What `config.luau` doesn't get either: each run must depend only on `current`.
const UNREPEATABLE_LIBRARY: &str = "os";
const UNREPEATABLE_MATH: [&str; 2] = ["random", "randomseed"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standard {
    All,
    /// For `config.luau`
    Repeatable,
}

impl Standard {
    pub fn libraries(self) -> impl Iterator<Item = (&'static str, Vec<&'static str>)> {
        LIBRARIES.iter().filter(move |(library, _)| self == Self::All || *library != UNREPEATABLE_LIBRARY).map(move |(library, names)| {
            let kept = |name: &&str| self == Self::All || *library != "math" || !UNREPEATABLE_MATH.contains(name);
            (*library, names.iter().copied().filter(kept).collect())
        })
    }

    /// Types for what scripts get, from Luau's own, which keeps its special checks (`string.format`'s
    /// arguments). Anything removed is nil, or empty.
    pub fn definitions(self) -> String {
        let mut out = String::new();
        for (library, names) in self.libraries() {
            let fields: Vec<String> = names.iter().map(|name| format!("    {name}: typeof({library}.{name}),\n")).collect();
            writeln!(out, "declare {library}: {{\n{}}}", fields.concat()).expect("writing to a String");
        }
        let unrepeatable = (self == Self::Repeatable).then_some(UNREPEATABLE_LIBRARY);
        for name in REMOVED.iter().copied().chain(unrepeatable) {
            // luau-lsp crashes if debug isn't a table
            let nothing = if name == "debug" { "{}" } else { "nil" };
            writeln!(out, "declare {name}: {nothing}").expect("writing to a String");
        }
        out
    }

    /// Removes what scripts don't get. Call before `Vm::seal`.
    pub(crate) fn keep_only(self, lua: &Lua) -> Result<()> {
        let globals = lua.globals();
        let libraries: Vec<_> = self.libraries().collect();
        let mut kept: BTreeSet<&str> = FUNCTIONS.iter().copied().collect();
        let mut disabled = Vec::new();
        for (library, names) in &libraries {
            kept.insert(library);
            let table: Table = globals.get(*library).lua_context(&format!("finding Luau's {library}"))?;
            disabled.extend(remove_others(&table, &names.iter().copied().collect())?.into_iter().map(|name| format!("{library}.{name}")));
        }
        for name in names_in(&globals)? {
            if !kept.contains(name.as_str())
                && let Value::Table(library) = globals.get(name.as_str()).lua_context("reading Luau's globals")?
                && name != "_G"
            {
                disabled.extend(names_in(&library)?.into_iter().map(|field| format!("{name}.{field}")));
            }
        }
        disabled.extend(remove_others(&globals, &kept)?);
        // The compiler calls some built-ins without looking up their names, so without this they'd still work
        lua.set_compiler(Compiler::new().set_disabled_builtins(disabled).set_mutable_globals(CHANGING));
        Ok(())
    }
}

fn names_in(table: &Table) -> Result<Vec<String>> {
    table.pairs::<String, Value>().map(|pair| pair.map(|(name, _)| name)).collect::<mlua::Result<_>>().lua_context("reading Luau's names")
}

/// The names removed. One in `kept` that isn't there is an error.
fn remove_others(table: &Table, kept: &BTreeSet<&str>) -> Result<Vec<String>> {
    let names = names_in(table)?;
    for name in kept {
        ensure!(names.iter().any(|n| n == name), "this Luau has no {name}");
    }
    let removed: Vec<String> = names.into_iter().filter(|name| !kept.contains(name.as_str())).collect();
    for name in &removed {
        table.raw_remove(name.as_str()).lua_context("removing one of Luau's names")?;
    }
    Ok(removed)
}

/// Luau's own do anything short, so they only differ in how long something long takes. `sort` compares
/// with a Luau function, where the time is checked.
const REPLACEMENTS: &str = r#"
local find_long, split_long = ...
local type, tonumber = type, tonumber
local find, split, sort = string.find, string.split, table.sort

local function long(text, part)
    return type(text) == "string" and type(part) == "string" and #part > 16 and #text * #part > 1000000
end

local function less(a, b)
    return a < b
end

function string.find(text, pattern, init, plain)
    if long(text, pattern) and (plain or not find(pattern, "[%^%$%*%+%?%.%(%[%%%-]")) then
        local from = if init == nil then 1 else tonumber(init)
        if from then
            return find_long(text, pattern, from)
        end
    end
    return find(text, pattern, init, plain)
end

function string.split(text, separator)
    if long(text, separator) then
        return split_long(text, separator)
    end
    return split(text, separator)
end

function table.sort(list, compare)
    return sort(list, if compare == nil then less else compare)
end
"#;

/// Replaces the built-ins that can take far longer than `CALL_LIMIT`. Call before `Vm::seal`.
pub(crate) fn replace_slow(lua: &Lua) -> Result<()> {
    let find_long = lua.create_function(|_, (text, part, from): (LuaString, LuaString, f64)| Ok(find_plain(&text.as_bytes(), &part.as_bytes(), from)));
    let split_long = lua.create_function(|lua, (text, separator): (LuaString, LuaString)| {
        let (text, separator) = (text.as_bytes(), separator.as_bytes());
        let finder = memmem::Finder::new(&*separator);
        let pieces = lua.create_table_with_capacity(finder.find_iter(&text).count() + 1, 0)?;
        let mut start = 0;
        for at in finder.find_iter(&text) {
            pieces.raw_push(lua.create_string(&text[start..at])?)?;
            start = at + separator.len();
        }
        pieces.raw_push(lua.create_string(&text[start..])?)?;
        Ok(pieces)
    });
    let replace: Function = lua.load(REPLACEMENTS).set_name("standard").into_function().lua_context("loading the replacements")?;
    let functions = (find_long.lua_context("creating string.find")?, split_long.lua_context("creating string.split")?);
    replace.call::<()>(functions).map_err(|e| anyhow::anyhow!("{e}")).context("replacing built-ins")
}

/// Where `part` first starts and ends in `text`, from 1. `from` is as `string.find` takes it: from the end if negative.
fn find_plain(text: &[u8], part: &[u8], from: f64) -> (Option<usize>, Option<usize>) {
    let from = from as i64;
    let length = text.len() as i64;
    let first = if from < 0 { length + from + 1 } else { from }.max(1);
    if first > length + 1 {
        return (None, None);
    }
    let skipped = first as usize - 1;
    match memmem::find(&text[skipped..], part) {
        Some(at) => (Some(skipped + at + 1), Some(skipped + at + part.len())),
        None => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::Vm;

    fn vm() -> Vm {
        let vm = Vm::new().unwrap();
        vm.seal().unwrap();
        vm
    }

    #[test]
    fn every_luau_global_is_kept_or_removed_on_purpose() {
        let lua = Lua::new();
        let names: BTreeSet<String> = names_in(&lua.globals()).unwrap().into_iter().collect();
        let listed = FUNCTIONS.iter().chain(REMOVED).copied().chain(LIBRARIES.iter().map(|(library, _)| *library));
        assert_eq!(names, listed.map(str::to_owned).collect());
    }

    #[test]
    fn scripts_get_exactly_what_is_listed() {
        for standard in [Standard::All, Standard::Repeatable] {
            let lua = Lua::new();
            standard.keep_only(&lua).unwrap();
            let libraries: Vec<_> = standard.libraries().collect();
            let globals: BTreeSet<String> = names_in(&lua.globals()).unwrap().into_iter().collect();
            assert_eq!(globals, FUNCTIONS.iter().copied().chain(libraries.iter().map(|(library, _)| *library)).map(str::to_owned).collect());
            for (library, names) in libraries {
                let has: BTreeSet<String> = names_in(&lua.globals().get(library).unwrap()).unwrap().into_iter().collect();
                assert_eq!(has, names.iter().map(|name| name.to_string()).collect(), "{library}");
            }
        }
    }

    #[test]
    fn what_was_removed_cant_be_called() {
        let vm = vm();
        for call in [
            "setmetatable({}, {})",
            "getmetatable('')",
            "rawget({}, 1)",
            "rawset({}, 1, 1)",
            "rawequal(1, 1)",
            "rawlen({})",
            "unpack({ 1 })",
            "buffer.create(4)",
            "buffer.readu8(nil, 0)",
            "coroutine.wrap(print)",
            "debug.traceback()",
            "loadstring('return 1')",
            "getfenv()",
            "require('./x')",
            "xpcall(print, print)",
            "string.pack('b', 1)",
            "('x'):pack('b')",
            "table.foreach({}, print)",
            "os.difftime(2, 1)",
        ] {
            let (name, _) = call.split_once('(').unwrap();
            for script in [format!("return {call}"), format!("local f = {name} return f()")] {
                if name.is_empty() && script.starts_with("local") {
                    continue;
                }
                let error = format!("{:#}", vm.load::<Value>(&script, "test").expect_err(&script));
                assert!(["nil value", "index nil", "missing method"].iter().any(|e| error.contains(e)), "{script}: {error}");
            }
        }
    }

    #[test]
    fn long_searches_and_sorts_are_quick_or_stopped() {
        for script in [
            "return string.find(string.rep('a', 8000000), string.rep('a', 4000000) .. 'b', 1, true)",
            "return string.find(string.rep('a', 8000000), string.rep('a', 4000000) .. 'b')",
            "return string.rep('a', 8000000):find(string.rep('a', 4000000) .. 'b', '1')",
            "return #string.split(string.rep('a', 8000000), string.rep('a', 4000000) .. 'b')",
            "local a, b = string.rep('a', 2000000) .. 'b', string.rep('a', 2000000) .. 'c'
             local t = table.create(200000, a) for i = 1, 200000, 2 do t[i] = b end table.sort(t)",
        ] {
            let started = Instant::now();
            let _ = vm().load::<Value>(script, "test");
            assert!(started.elapsed() < Duration::from_secs(2), "{script}: {:?}", started.elapsed());
        }
    }

    #[test]
    fn replacements_work_as_luaus_do() {
        let (ours, luaus) = (vm(), Lua::new());
        let parts = "local x = string.rep('x', 2000) local a = string.rep('a', 2000) local text = x .. a .. x .. a .. x ";
        let mut scripts: Vec<String> = ["nil", "1", "0", "2000", "2001", "2002", "-1", "-4000", "-4001", "-99999", "10000", "10001", "10002", "2.9", "'2500'"]
            .iter()
            .flat_map(|init| [format!("{parts} return text:find(a, {init}, true)"), format!("{parts} return string.find(text, a, {init})")])
            .collect();
        scripts.extend(
            [
                "return table.concat(text:split(a), ',')",
                "return #string.split(a .. text .. a, a)",
                "return text:find(a .. '.')",
                "return text:find(a .. '.', 1, true)",
                "return text:find(a .. '%a()')",
            ]
            .map(|s| format!("{parts} {s}")),
        );
        scripts.extend(
            [
                "return ('a.b'):find('.', 1, true)",
                "return ('hello'):find('l+')",
                "return ('hello'):find('')",
                "return string.find(12345, 34)",
                "return table.concat(('a,b,,c'):split(), '|')",
                "return table.concat(('abc'):split(''), '|')",
                "local t = { 3, 1, 2 } table.sort(t) return table.concat(t, ' ')",
                "local t = { 'b', 'a', 'c' } table.sort(t, function(x, y) return x > y end) return table.concat(t, ' ')",
                "return (pcall(table.sort, { 1, 'a' }))",
                "return (pcall(table.sort, { 2, 1 }, 5))",
                "return (pcall(string.find))",
                "return (pcall(string.find, 'a', 'b', {}))",
                "return (pcall(string.split, {}))",
            ]
            .map(str::to_owned),
        );
        for script in scripts {
            let expected: Vec<Value> = luaus.load(&script).call::<mlua::MultiValue>(()).unwrap().into_iter().collect();
            let got: Vec<Value> = ours.load::<mlua::MultiValue>(&script, "test").unwrap().into_iter().collect();
            let text = |values: Vec<Value>| values.iter().map(|v| v.to_string().unwrap()).collect::<Vec<_>>();
            let (mut expected, mut got) = (text(expected), text(got));
            // Not found is one nil from Luau's and two from ours
            for values in [&mut expected, &mut got] {
                while values.last().is_some_and(|v| v == "nil") {
                    values.pop();
                }
            }
            assert_eq!(got, expected, "{}", script.trim_start_matches(parts));
        }
    }
}
