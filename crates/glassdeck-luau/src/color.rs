//! `color`, for every script but bridge.luau: Luau's checker knows only 3-wide `vector.create`, and
//! colours carry alpha.

use anyhow::Result;
use mlua::{Lua, Table, Value, Vector};

use crate::LuaResultExt;
use crate::options::{format_color, parse_color};

pub fn color_api(lua: &Lua) -> Result<Table> {
    let color = lua.create_table().lua_context("creating color")?;
    let hex = lua.create_function(|_, hex: String| {
        let [r, g, b, a] = parse_color(&hex).map_err(|e| mlua::Error::runtime(format!("color.hex: {e:#}")))?;
        Ok(Vector::new(r, g, b, a))
    });
    color.set("hex", hex.lua_context("creating color.hex")?).lua_context("installing color.hex")?;
    let rgb = lua.create_function(|_, (r, g, b, a): (f32, f32, f32, Option<f32>)| {
        Ok(Vector::new(r / 255.0, g / 255.0, b / 255.0, a.unwrap_or(255.0) / 255.0))
    });
    color.set("rgb", rgb.lua_context("creating color.rgb")?).lua_context("installing color.rgb")?;
    let hsv_of = lua.create_function(|_, (h, s, v, a): (f32, f32, f32, Option<f32>)| Ok(hsv(h, s, v, a.unwrap_or(1.0))));
    color.set("hsv", hsv_of.lua_context("creating color.hsv")?).lua_context("installing color.hsv")?;
    let alpha = lua.create_function(|_, (c, a): (Value, f32)| {
        let c = colour("color.alpha", c).map_err(mlua::Error::runtime)?;
        Ok(Vector::new(c.x(), c.y(), c.z(), a))
    });
    color.set("alpha", alpha.lua_context("creating color.alpha")?).lua_context("installing color.alpha")?;
    let to_hex = lua.create_function(|_, c: Value| {
        let c = colour("color.to_hex", c).map_err(mlua::Error::runtime)?;
        Ok(format_color([c.x(), c.y(), c.z(), c.w()]))
    });
    color.set("to_hex", to_hex.lua_context("creating color.to_hex")?).lua_context("installing color.to_hex")?;
    let linear = lua.create_function(|lua, (colors, angle): (Vec<Value>, Option<f32>)| {
        let gradient = gradient(lua, "linear", colors)?;
        gradient.set("angle", angle.unwrap_or(DEFAULT_LINEAR_ANGLE))?;
        Ok(gradient)
    });
    color.set("linear", linear.lua_context("creating color.linear")?).lua_context("installing color.linear")?;
    let radial = lua.create_function(|lua, colors: Vec<Value>| gradient(lua, "radial", colors));
    color.set("radial", radial.lua_context("creating color.radial")?).lua_context("installing color.radial")?;
    Ok(color)
}

/// As in CSS, a linear gradient with no angle runs top to bottom.
const DEFAULT_LINEAR_ANGLE: f32 = 180.0;

/// A colour argument, which only a vector is: a hex string goes through `color.hex` first.
pub fn colour(name: &str, value: Value) -> Result<Vector, String> {
    match value {
        Value::Vector(vector) => Ok(vector),
        Value::String(_) => Err(format!("{name}: a colour must be a Color, such as color.hex(\"#ffffff\"), not a string")),
        Value::Integer(_) | Value::Number(_) => Err(format!("{name}: a colour must be a Color, such as color.hex(\"#ffffff\"), not a number")),
        other => Err(format!("{name}: a colour must be a Color, such as color.hex(\"#ffffff\"), not a {}", other.type_name())),
    }
}

/// `{ kind = kind, colors = { ... } }`.
fn gradient(lua: &Lua, kind: &str, colors: Vec<Value>) -> mlua::Result<Table> {
    if colors.len() < 2 {
        return Err(mlua::Error::runtime(format!("color.{kind}: give it two colours or more")));
    }
    let vectors = lua.create_table()?;
    for (i, color) in colors.into_iter().enumerate() {
        vectors.raw_push(colour(&format!("color.{kind}, colour {}", i + 1), color).map_err(mlua::Error::runtime)?)?;
    }
    let gradient = lua.create_table()?;
    gradient.set("kind", kind)?;
    gradient.set("colors", vectors)?;
    Ok(gradient)
}

/// Hue in degrees, saturation and value from 0 to 1.
pub fn hsv(h: f32, s: f32, v: f32, a: f32) -> Vector {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    Vector::new(r + m, g + m, b + m, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_and_to_hex_round_trip_a_colour() {
        let lua = Lua::new();
        lua.globals().set("color", color_api(&lua).unwrap()).unwrap();
        let hex: String = lua.load(r##"return color.to_hex(color.alpha(color.hex("#7ca9ff"), 0.5))"##).eval().unwrap();
        assert_eq!(hex, "#7ca9ff80");
    }

    #[test]
    fn hex_strings_are_not_colours() {
        let lua = Lua::new();
        lua.globals().set("color", color_api(&lua).unwrap()).unwrap();
        for call in [r##"color.alpha("#ffffff", 1)"##, r##"color.linear({ "#000000", color.hex("#ffffff") })"##] {
            let error = lua.load(call).exec().unwrap_err().to_string();
            assert!(error.contains("not a string"), "{call}: {error}");
        }
    }

    #[test]
    fn hues_land_on_their_primaries() {
        let red = hsv(0.0, 1.0, 1.0, 1.0);
        assert_eq!((red.x(), red.y(), red.z()), (1.0, 0.0, 0.0));
        let blue = hsv(240.0, 1.0, 1.0, 1.0);
        assert_eq!((blue.x(), blue.y(), blue.z()), (0.0, 0.0, 1.0));
    }
}
