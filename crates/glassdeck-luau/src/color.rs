//! `color.hex`, `color.rgb` and `color.hsv`, for every script that builds colours: Luau's checker
//! knows only 3-wide `vector.create`, and colours carry alpha.

use anyhow::Result;
use mlua::{Lua, Table, Value, Vector};

use crate::LuaResultExt;
use crate::options::parse_color;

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

/// `{ kind = kind, colors = { ... } }`, each colour a vector, from colours given as hex or vectors.
fn gradient(lua: &Lua, kind: &str, colors: Vec<Value>) -> mlua::Result<Table> {
    if colors.len() < 2 {
        return Err(mlua::Error::runtime(format!("color.{kind}: give it two colours or more")));
    }
    let vectors = lua.create_table()?;
    for (i, color) in colors.into_iter().enumerate() {
        let vector = match color {
            Value::Vector(vector) => vector,
            Value::String(hex) => {
                let [r, g, b, a] = parse_color(&hex.to_str()?).map_err(|e| mlua::Error::runtime(format!("color.{kind}: {e:#}")))?;
                Vector::new(r, g, b, a)
            }
            other => return Err(mlua::Error::runtime(format!("color.{kind}: colour {} is a {}, not a hex string or a colour", i + 1, other.type_name()))),
        };
        vectors.raw_push(vector)?;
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
    fn hues_land_on_their_primaries() {
        let red = hsv(0.0, 1.0, 1.0, 1.0);
        assert_eq!((red.x(), red.y(), red.z()), (1.0, 0.0, 0.0));
        let blue = hsv(240.0, 1.0, 1.0, 1.0);
        assert_eq!((blue.x(), blue.y(), blue.z()), (0.0, 0.0, 1.0));
    }
}
