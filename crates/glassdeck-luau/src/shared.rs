//! What every script gets, in either half and every kind of package: `color`, `format`, `ease` and `locale`.

use anyhow::Result;
use mlua::{Lua, Table};

use crate::LuaResultExt;
use crate::color::color_api;

pub fn install_shared(lua: &Lua) -> Result<()> {
    let globals = lua.globals();
    globals.set("color", color_api(lua)?).lua_context("installing color")?;
    globals.set("format", format_api(lua)?).lua_context("installing format")?;
    globals.set("ease", ease_api(lua)?).lua_context("installing ease")?;
    globals.set("locale", crate::locale::locale_api(lua)?).lua_context("installing locale")?;
    Ok(())
}

type FormatCall = fn(f64) -> Result<String, String>;
type Curve = fn(f64) -> f64;

fn format_api(lua: &Lua) -> Result<Table> {
    let format = lua.create_table().lua_context("creating format")?;
    let calls: [(&str, FormatCall); 3] = [("bytes", bytes_text), ("duration", duration_text), ("percent", percent_text)];
    for (name, text) in calls {
        let call = lua.create_function(move |_, n: f64| text(n).map_err(|e| mlua::Error::runtime(format!("format.{name}: {e}"))));
        format.set(name, call.lua_context(&format!("creating format.{name}"))?).lua_context(&format!("installing format.{name}"))?;
    }
    crate::strict(lua, &format, calls.iter().map(|(name, _)| (*name).to_owned()).collect(), |name, known| format!("format has no {name}; it has {known}"))?;
    Ok(format)
}

const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];

/// 1024 per step, with the labels Windows shows: "980 B", "512 KB", "3.2 GB".
fn bytes_text(n: f64) -> Result<String, String> {
    if !n.is_finite() || n < 0.0 {
        return Err(format!("{n} isn't a number of bytes"));
    }
    let mut value = n;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    Ok(match unit {
        0 => format!("{} B", value.round()),
        _ if value < 10.0 => format!("{value:.1} {}", UNITS[unit]),
        _ => format!("{value:.0} {}", UNITS[unit]),
    })
}

/// "4:09", or "1:05:03" from an hour.
fn duration_text(seconds: f64) -> Result<String, String> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(format!("{seconds} isn't a number of seconds"));
    }
    let whole = seconds.floor() as u64;
    let (hours, minutes, seconds) = (whole / 3600, whole % 3600 / 60, whole % 60);
    Ok(if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") })
}

/// 42.4 -> "42%".
fn percent_text(n: f64) -> Result<String, String> {
    if !n.is_finite() {
        return Err(format!("{n} isn't a percentage"));
    }
    Ok(format!("{n:.0}%"))
}

fn ease_api(lua: &Lua) -> Result<Table> {
    let ease = lua.create_table().lua_context("creating ease")?;
    let curves: [(&str, Curve); 6] =
        [("linear", |t| t), ("in_cubic", in_cubic), ("out_cubic", out_cubic), ("in_out_cubic", in_out_cubic), ("out_back", out_back), ("out_elastic", out_elastic)];
    for (name, curve) in curves {
        let call = lua.create_function(move |_, t: f64| {
            if t.is_nan() {
                return Err(mlua::Error::runtime(format!("ease.{name}: t is NaN")));
            }
            Ok(curve(t.clamp(0.0, 1.0)))
        });
        ease.set(name, call.lua_context(&format!("creating ease.{name}"))?).lua_context(&format!("installing ease.{name}"))?;
    }
    crate::strict(lua, &ease, curves.iter().map(|(name, _)| (*name).to_owned()).collect(), |name, known| format!("ease has no {name}; it has {known}"))?;
    Ok(ease)
}

fn in_cubic(t: f64) -> f64 {
    t * t * t
}

fn out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

fn in_out_cubic(t: f64) -> f64 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Goes about 10% past 1, then settles back.
fn out_back(t: f64) -> f64 {
    const OVERSHOOT: f64 = 1.70158;
    1.0 + (OVERSHOOT + 1.0) * (t - 1.0).powi(3) + OVERSHOOT * (t - 1.0).powi(2)
}

/// Springs past 1 and back a few times before it settles.
fn out_elastic(t: f64) -> f64 {
    const PERIOD: f64 = std::f64::consts::TAU / 3.0;
    if t == 0.0 || t == 1.0 { t } else { 2f64.powf(-10.0 * t) * ((t * 10.0 - 0.75) * PERIOD).sin() + 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    #[test]
    fn bytes_count_1024_per_step() {
        assert_eq!(bytes_text(980.0).unwrap(), "980 B");
        assert_eq!(bytes_text(512.0 * 1024.0).unwrap(), "512 KB");
        assert_eq!(bytes_text(3.2 * 1024.0 * 1024.0 * 1024.0).unwrap(), "3.2 GB");
        assert_eq!(bytes_text(66_157_793_280.0).unwrap(), "62 GB");
        assert_eq!(bytes_text(0.0).unwrap(), "0 B");
        assert!(bytes_text(-1.0).is_err() && bytes_text(f64::NAN).is_err());
    }

    #[test]
    fn durations_and_percentages_read_as_people_write_them() {
        assert_eq!(duration_text(249.9).unwrap(), "4:09");
        assert_eq!(duration_text(3903.0).unwrap(), "1:05:03");
        assert_eq!(duration_text(0.0).unwrap(), "0:00");
        assert!(duration_text(-1.0).is_err());
        assert_eq!(percent_text(42.4).unwrap(), "42%");
        assert_eq!(percent_text(99.6).unwrap(), "100%");
        assert!(percent_text(f64::INFINITY).is_err());
    }

    #[test]
    fn curves_start_at_0_and_end_at_1() {
        for curve in [in_cubic, out_cubic, in_out_cubic, out_back, out_elastic] {
            assert!(curve(0.0).abs() < 1e-9 && (curve(1.0) - 1.0).abs() < 1e-9);
        }
        assert!(out_back(0.6) > 1.0, "out_back overshoots");
        assert_eq!(in_out_cubic(0.5), 0.5);
    }

    #[test]
    fn scripts_get_all_three() {
        let vm = Vm::new().unwrap();
        install_shared(vm.lua()).unwrap();
        vm.seal().unwrap();
        let (size, eased, clamped): (String, f64, f64) = vm.load("return format.bytes(2048), ease.out_cubic(0.5), ease.in_cubic(2)", "t").unwrap();
        assert_eq!((size.as_str(), eased, clamped), ("2.0 KB", 0.875, 1.0));
        assert!(format!("{:#}", vm.load::<()>("format.percent(0/0)", "t").unwrap_err()).contains("format.percent"));
        assert!(format!("{:#}", vm.load::<()>("ease.in_out_quad(0.5)", "t").unwrap_err()).contains("ease has no in_out_quad; it has linear, in_cubic"));
        assert!(color_api(vm.lua()).is_ok());
    }
}
