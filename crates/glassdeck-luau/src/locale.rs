//! `locale`: the PC user's regional settings, in every script. Each program says what they are: glassdeckd
//! and the app read the PC's, the receiver hears them over the Link, and a renderer is started with them.
//! Scripts read them on every access, so a change reaches scripts that are already running.

use std::sync::Mutex;

use anyhow::{Context, Result};
pub use glassdeck_platform::preferences::{Locale, Temperature};
use mlua::{IntoLua, Lua, Table, Value};

use crate::LuaResultExt;

static LOCALE: Mutex<Option<Locale>> = Mutex::new(None);

/// How the receiver hands its locale to a renderer it starts: `Locale::encode`'s text.
pub const LOCALE_VARIABLE: &str = "GLASSDECK_LOCALE";

/// A renderer's locale, as the receiver started it with, if it did.
pub fn take_locale_from_environment() -> Result<()> {
    match std::env::var(LOCALE_VARIABLE) {
        Ok(text) => set_locale(Locale::decode(&text).with_context(|| format!("reading {LOCALE_VARIABLE}"))?),
        Err(std::env::VarError::NotPresent) => {}
        Err(e) => return Err(e).with_context(|| format!("reading {LOCALE_VARIABLE}")),
    }
    Ok(())
}

/// What every script in this process reads from now on.
pub fn set_locale(locale: Locale) {
    *LOCALE.lock().expect("the locale isn't poisoned") = Some(locale);
}

/// What scripts read: what this process was told, or `Locale::never_told()`.
pub fn current_locale() -> Locale {
    LOCALE.lock().expect("the locale isn't poisoned").clone().unwrap_or_else(Locale::never_told)
}

const FIELDS: [&str; 4] = ["language", "hour24", "temperature", "decimal"];

pub(crate) fn locale_api(lua: &Lua) -> Result<Table> {
    let locale = lua.create_table().lua_context("creating locale")?;
    let meta = lua.create_table().lua_context("creating locale")?;
    let read = lua
        .create_function(|lua, (_, field): (Value, String)| {
            let now = current_locale();
            match field.as_str() {
                "language" => now.language.into_lua(lua),
                "hour24" => Ok(Value::Boolean(now.hour24)),
                "temperature" => match now.temperature {
                    Temperature::Celsius => "C",
                    Temperature::Fahrenheit => "F",
                }
                .into_lua(lua),
                "decimal" => now.decimal.into_lua(lua),
                _ => Err(mlua::Error::runtime(format!("locale has no {field}; it has {}", FIELDS.join(", ")))),
            }
        })
        .lua_context("creating locale")?;
    meta.set("__index", read).lua_context("creating locale")?;
    let write = lua.create_function(|_, (_, field): (Value, Value)| -> mlua::Result<()> {
        Err(mlua::Error::runtime(format!("locale.{} is the PC's setting, which scripts can't change", field.to_string().unwrap_or_default())))
    });
    meta.set("__newindex", write.lua_context("creating locale")?).lua_context("creating locale")?;
    locale.set_metatable(Some(meta)).lua_context("creating locale")?;
    Ok(locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    #[test]
    fn scripts_read_the_latest_locale_and_cant_change_it() {
        let vm = Vm::new().unwrap();
        vm.lua().globals().set("locale", locale_api(vm.lua()).unwrap()).unwrap();
        vm.seal().unwrap();
        set_locale(Locale { language: "en-US".into(), hour24: false, temperature: Temperature::Fahrenheit, decimal: ".".into() });
        let (language, hour24, unit): (String, bool, String) = vm.load("return locale.language, locale.hour24, locale.temperature", "t").unwrap();
        assert_eq!((language.as_str(), hour24, unit.as_str()), ("en-US", false, "F"));
        set_locale(Locale { language: "de-DE".into(), hour24: true, temperature: Temperature::Celsius, decimal: ",".into() });
        let (decimal, unit): (String, String) = vm.load("return locale.decimal, locale.temperature", "t").unwrap();
        assert_eq!((decimal.as_str(), unit.as_str()), (",", "C"), "a running script sees the change");
        let read_later: mlua::Function = vm.load("return function() return locale.decimal end", "t").unwrap();
        set_locale(Locale { language: "en-GB".into(), hour24: true, temperature: Temperature::Celsius, decimal: ".".into() });
        assert_eq!(read_later.call::<String>(()).unwrap(), ".", "so does a function loaded before it");
        let unknown = format!("{:#}", vm.load::<()>("return locale.currency", "t").unwrap_err());
        assert!(unknown.contains("locale has no currency; it has language, hour24, temperature, decimal"), "{unknown}");
        let written = format!("{:#}", vm.load::<()>("locale.hour24 = false", "t").unwrap_err());
        assert!(written.contains("locale.hour24 is the PC's setting"), "{written}");
    }
}
