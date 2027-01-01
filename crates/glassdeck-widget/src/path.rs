//! `path`: shapes built once in `keyboard.luau` and drawn with `ui:path`. A `Path` is built with
//! `move`, `line`, `quad`, `cubic`, `arc` and `close`, each returning the path so calls chain; or
//! made whole by `path.circle`, `path.rect`, `path.polygon`, or `path.svg` for SVG path data. Points
//! are vectors.

use std::sync::Arc;

use anyhow::Result;
use glassdeck_luau::LuaResultExt;
use kurbo::{Arc as ArcSegment, BezPath, Circle, PathEl, Point, Rect, RoundedRect, Shape, Vec2};
use mlua::{AnyUserData, Buffer, FromLua, Lua, Table, UserData, UserDataMethods, Value};

use crate::vectors::{xy, xy_or_both};

/// How closely an arc's curves follow the circle, in the path's own units.
const ARC_TOLERANCE: f64 = 0.01;
/// The furthest a path can reach from 0. Curves are split into more pieces the bigger they are.
pub const MAX_REACH: f64 = 1e6;
/// The biggest number in SVG path data. A flag can run into the number after it, so this has room for
/// that. What the data draws still has to be within `MAX_REACH`.
const MAX_SVG_NUMBER: f64 = 1e12;
/// The longest SVG path data: a few characters can make many curves.
const MAX_SVG_DATA: usize = 64 * 1024;

/// A number from a script that's within `MAX_REACH` of 0.
struct Reach(f64);

impl FromLua for Reach {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        let number = f64::from_lua(value, lua)?;
        if within_reach(number) { Ok(Self(number)) } else { Err(mlua::Error::runtime(format!("{number} must be between -{MAX_REACH} and {MAX_REACH}"))) }
    }
}

/// A point from a script: a vector within `MAX_REACH` of 0 both ways.
struct At(Point);

impl FromLua for At {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        let (x, y) = xy(&value).map_err(mlua::Error::runtime)?;
        let point = Point::new(f64::from(x), f64::from(y));
        if within_reach(point.x) && within_reach(point.y) {
            Ok(Self(point))
        } else {
            Err(mlua::Error::runtime(format!("({x}, {y}) isn't within {MAX_REACH} of 0")))
        }
    }
}

/// A width and height from a script: a vector, or one number for both, within `MAX_REACH`.
struct Extent(f64, f64);

impl FromLua for Extent {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        let (w, h) = xy_or_both(&value).map_err(mlua::Error::runtime)?;
        let (w, h) = (f64::from(w), f64::from(h));
        if within_reach(w) && within_reach(h) { Ok(Self(w, h)) } else { Err(mlua::Error::runtime(format!("{w} by {h} isn't within {MAX_REACH}"))) }
    }
}

/// False for NaN too.
fn within_reach(number: f64) -> bool {
    number.abs() <= MAX_REACH
}

/// Whether every point of `path` is within `MAX_REACH`.
pub fn is_within_reach(path: &BezPath) -> bool {
    let near = |p: &Point| within_reach(p.x) && within_reach(p.y);
    path.elements().iter().all(|element| match element {
        PathEl::MoveTo(p) | PathEl::LineTo(p) => near(p),
        PathEl::QuadTo(a, p) => near(a) && near(p),
        PathEl::CurveTo(a, b, p) => near(a) && near(b) && near(p),
        PathEl::ClosePath => true,
    })
}

/// The same arc with at most two turns: it covers the same circle and ends at the same place.
pub fn without_extra_turns(degrees: f64) -> f64 {
    if degrees.abs() <= 720.0 { degrees } else { 360f64.copysign(degrees) + degrees % 360.0 }
}

/// Whether every number in SVG path data is small enough to read it: an arc's curves are made as it's read.
pub fn svg_numbers_fit(data: &str) -> bool {
    let bytes = data.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_digit() && bytes[at] != b'.' {
            at += 1;
            continue;
        }
        let start = at;
        at = digits(at);
        if bytes.get(at) == Some(&b'.') {
            at = digits(at + 1);
        }
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
            at = digits(at + 1 + sign);
        }
        if data[start..at].parse::<f64>().is_ok_and(|number| number > MAX_SVG_NUMBER) {
            return false;
        }
    }
    true
}

/// A path as `keyboard.luau` holds it. Drawing shares it; changing it after copies it first.
#[derive(Default)]
pub struct LuaPath {
    pub path: Arc<BezPath>,
    /// As big as the path, which is outside Luau's memory, so the path counts towards its script's limit.
    counted: Option<Buffer>,
}

impl LuaPath {
    fn new(lua: &Lua, path: BezPath) -> mlua::Result<Self> {
        let mut made = Self { path: Arc::new(path), counted: None };
        made.count(lua, 0)?;
        Ok(made)
    }

    /// Counts the path with `more` elements, before they're added. An error if the script has no memory
    /// left for them.
    fn count(&mut self, lua: &Lua, more: usize) -> mlua::Result<()> {
        let needed = (self.path.elements().len() + more) * size_of::<PathEl>();
        if needed > self.counted.as_ref().map_or(0, Buffer::len) {
            self.counted = Some(lua.create_buffer_with_capacity(needed.next_power_of_two())?);
        }
        Ok(())
    }

    fn edit(&mut self) -> &mut BezPath {
        Arc::make_mut(&mut self.path)
    }

    /// Where the pen is: the last point drawn to, or `None` on an empty path or after `close`.
    fn pen(&self) -> Option<Point> {
        match self.path.elements().last()? {
            PathEl::ClosePath => None,
            element => element.end_point(),
        }
    }

    /// Draws to `point`, or starts there if nothing is being drawn.
    fn reach(&mut self, point: Point) {
        match self.pen() {
            Some(_) => self.edit().line_to(point),
            None => self.edit().move_to(point),
        }
    }

    fn needs_pen(&self, call: &str) -> mlua::Result<()> {
        match self.pen() {
            Some(_) => Ok(()),
            None => Err(mlua::Error::runtime(format!("path:{call}: start with path:move first"))),
        }
    }
}

/// Where an angle lands on a circle: degrees clockwise from 12 o'clock, as `ui:arc` takes them.
fn on_circle(centre: Point, r: f64, degrees: f64) -> Point {
    let radians = degrees.to_radians();
    Point::new(centre.x + r * radians.sin(), centre.y - r * radians.cos())
}

impl UserData for LuaPath {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_function("move", |lua, (this, At(to)): (AnyUserData, At)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.count(lua, 1)?;
            path.edit().move_to(to);
            drop(path);
            Ok(this)
        });
        methods.add_function("line", |lua, (this, At(to)): (AnyUserData, At)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.needs_pen("line")?;
            path.count(lua, 1)?;
            path.edit().line_to(to);
            drop(path);
            Ok(this)
        });
        methods.add_function("quad", |lua, (this, At(control), At(to)): (AnyUserData, At, At)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.needs_pen("quad")?;
            path.count(lua, 1)?;
            path.edit().quad_to(control, to);
            drop(path);
            Ok(this)
        });
        methods.add_function("cubic", |lua, (this, At(a), At(b), At(to)): (AnyUserData, At, At, At)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.needs_pen("cubic")?;
            path.count(lua, 1)?;
            path.edit().curve_to(a, b, to);
            drop(path);
            Ok(this)
        });
        methods.add_function("arc", |lua, (this, At(centre), Reach(r), Reach(from), Reach(to)): (AnyUserData, At, Reach, Reach, Reach)| {
            if r <= 0.0 {
                return Err(mlua::Error::runtime(format!("path:arc: the radius must be above 0, not {r}")));
            }
            // kurbo measures from 3 o'clock, turning clockwise on a screen whose y runs down
            let sweep = without_extra_turns(to - from);
            let arc = ArcSegment::new(centre, Vec2::new(r, r), (from - 90.0).to_radians(), sweep.to_radians(), 0.0);
            let mut curves = Vec::new();
            arc.to_cubic_beziers(ARC_TOLERANCE, |a, b, end| curves.push(PathEl::CurveTo(a, b, end)));
            let mut path = this.borrow_mut::<Self>()?;
            path.count(lua, 1 + curves.len())?;
            path.reach(on_circle(centre, r, from));
            path.edit().extend(curves);
            drop(path);
            Ok(this)
        });
        methods.add_function("close", |lua, this: AnyUserData| {
            let mut path = this.borrow_mut::<Self>()?;
            path.count(lua, 1)?;
            path.edit().close_path();
            drop(path);
            Ok(this)
        });
    }
}

/// The `path` table: `path.new()` and the ready-made shapes.
pub fn path_api(lua: &Lua) -> Result<Table> {
    let api = lua.create_table().lua_context("creating path")?;
    let make = |f: mlua::Function, name: &str| api.set(name, f).lua_context(&format!("installing path.{name}"));
    make(lua.create_function(|_, ()| Ok(LuaPath::default())).lua_context("creating path.new")?, "new")?;
    make(
        lua.create_function(|lua, (At(centre), Reach(r)): (At, Reach)| {
            if r <= 0.0 {
                return Err(mlua::Error::runtime(format!("path.circle: the radius must be above 0, not {r}")));
            }
            LuaPath::new(lua, Circle::new(centre, r).to_path(ARC_TOLERANCE))
        })
        .lua_context("creating path.circle")?,
        "circle",
    )?;
    make(
        lua.create_function(|lua, (At(at), Extent(w, h), radius): (At, Extent, Option<Reach>)| {
            if w <= 0.0 || h <= 0.0 {
                return Err(mlua::Error::runtime(format!("path.rect: width and height must be above 0, not {w} by {h}")));
            }
            let radius = radius.map_or(0.0, |Reach(radius)| radius).clamp(0.0, w.min(h) / 2.0);
            LuaPath::new(lua, RoundedRect::from_rect(Rect::new(at.x, at.y, at.x + w, at.y + h), radius).to_path(ARC_TOLERANCE))
        })
        .lua_context("creating path.rect")?,
        "rect",
    )?;
    make(
        lua.create_function(|lua, points: Vec<At>| {
            if points.len() < 3 {
                return Err(mlua::Error::runtime("path.polygon: give it three points or more, as { p1, p2, p3 }"));
            }
            let mut made = LuaPath::default();
            made.count(lua, points.len() + 1)?;
            let path = made.edit();
            for (i, At(point)) in points.into_iter().enumerate() {
                if i == 0 { path.move_to(point) } else { path.line_to(point) }
            }
            path.close_path();
            Ok(made)
        })
        .lua_context("creating path.polygon")?,
        "polygon",
    )?;
    make(
        lua.create_function(|lua, data: String| {
            if data.len() > MAX_SVG_DATA {
                return Err(mlua::Error::runtime(format!("path.svg: path data can be up to {MAX_SVG_DATA} characters, not {}", data.len())));
            }
            let too_big = || mlua::Error::runtime(format!("path.svg: the path can't go past {MAX_REACH}"));
            if !svg_numbers_fit(&data) {
                return Err(too_big());
            }
            let path = BezPath::from_svg(&data).map_err(|e| mlua::Error::runtime(format!("path.svg: invalid SVG path data: {e}")))?;
            if is_within_reach(&path) { LuaPath::new(lua, path) } else { Err(too_big()) }
        })
        .lua_context("creating path.svg")?,
        "svg",
    )?;
    Ok(api)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_turns_are_dropped_and_the_end_stays() {
        for (degrees, kept) in [(0.0, 0.0), (270.0, 270.0), (-720.0, -720.0), (721.0, 361.0), (-1170.0, -450.0), (1e6, 640.0)] {
            assert_eq!(without_extra_turns(degrees), kept, "{degrees}");
        }
    }

    #[test]
    fn svg_numbers_are_checked_however_they_are_written() {
        for fits in ["M0 0L10-20.5.5e3z", "a25,25 0 01500000,3", "M-1e-300 .5", "M 1e", ""] {
            assert!(svg_numbers_fit(fits), "{fits}");
        }
        for too_big in ["M0 0A1e300 1 0 0 1 5 5", "M0,0a1 1E+20 0 0 1 5 5", "M-99999999999999 0", "M1.5.5-3e13", "M1e999 0"] {
            assert!(!svg_numbers_fit(too_big), "{too_big}");
        }
    }
}
