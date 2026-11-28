//! `path`: shapes built once in `keyboard.luau` and drawn with `ui:path`. A `Path` is built with
//! `move`, `line`, `quad`, `cubic`, `arc` and `close`, each returning the path so calls chain; or
//! made whole by `path.circle`, `path.rect`, `path.polygon`, or `path.svg` for SVG path data.

use std::sync::Arc;

use anyhow::Result;
use glassdeck_luau::LuaResultExt;
use kurbo::{Arc as ArcSegment, BezPath, Circle, PathEl, Point, Rect, RoundedRect, Shape, Vec2};
use mlua::{AnyUserData, Lua, Table, UserData, UserDataMethods};

/// How closely an arc's curves follow the circle, in the path's own units.
const ARC_TOLERANCE: f64 = 0.01;

/// A path as `keyboard.luau` holds it. Drawing shares it; changing it after copies it first.
#[derive(Clone, Debug, Default)]
pub struct LuaPath(pub Arc<BezPath>);

impl LuaPath {
    fn edit(&mut self) -> &mut BezPath {
        Arc::make_mut(&mut self.0)
    }

    /// Where the pen is: the last point drawn to, or `None` on an empty path or after `close`.
    fn pen(&self) -> Option<Point> {
        match self.0.elements().last()? {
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
        methods.add_function("move", |_, (this, x, y): (AnyUserData, f64, f64)| {
            this.borrow_mut::<Self>()?.edit().move_to((x, y));
            Ok(this)
        });
        methods.add_function("line", |_, (this, x, y): (AnyUserData, f64, f64)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.needs_pen("line")?;
            path.edit().line_to((x, y));
            drop(path);
            Ok(this)
        });
        methods.add_function("quad", |_, (this, cx, cy, x, y): (AnyUserData, f64, f64, f64, f64)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.needs_pen("quad")?;
            path.edit().quad_to((cx, cy), (x, y));
            drop(path);
            Ok(this)
        });
        methods.add_function("cubic", |_, (this, ax, ay, bx, by, x, y): (AnyUserData, f64, f64, f64, f64, f64, f64)| {
            let mut path = this.borrow_mut::<Self>()?;
            path.needs_pen("cubic")?;
            path.edit().curve_to((ax, ay), (bx, by), (x, y));
            drop(path);
            Ok(this)
        });
        methods.add_function("arc", |_, (this, cx, cy, r, from, to): (AnyUserData, f64, f64, f64, f64, f64)| {
            if r <= 0.0 {
                return Err(mlua::Error::runtime(format!("path:arc: radius {r} isn't above 0")));
            }
            let mut path = this.borrow_mut::<Self>()?;
            let centre = Point::new(cx, cy);
            path.reach(on_circle(centre, r, from));
            // kurbo measures from 3 o'clock, turning clockwise on a screen whose y runs down
            let arc = ArcSegment::new(centre, Vec2::new(r, r), (from - 90.0).to_radians(), (to - from).to_radians(), 0.0);
            let edit = path.edit();
            arc.to_cubic_beziers(ARC_TOLERANCE, |a, b, end| edit.curve_to(a, b, end));
            drop(path);
            Ok(this)
        });
        methods.add_function("close", |_, this: AnyUserData| {
            this.borrow_mut::<Self>()?.edit().close_path();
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
        lua.create_function(|_, (cx, cy, r): (f64, f64, f64)| {
            if r <= 0.0 {
                return Err(mlua::Error::runtime(format!("path.circle: radius {r} isn't above 0")));
            }
            Ok(LuaPath(Arc::new(Circle::new((cx, cy), r).to_path(ARC_TOLERANCE))))
        })
        .lua_context("creating path.circle")?,
        "circle",
    )?;
    make(
        lua.create_function(|_, (x, y, w, h, radius): (f64, f64, f64, f64, Option<f64>)| {
            if w <= 0.0 || h <= 0.0 {
                return Err(mlua::Error::runtime(format!("path.rect: {w} by {h} isn't above 0 both ways")));
            }
            let radius = radius.unwrap_or(0.0).clamp(0.0, w.min(h) / 2.0);
            Ok(LuaPath(Arc::new(RoundedRect::from_rect(Rect::new(x, y, x + w, y + h), radius).to_path(ARC_TOLERANCE))))
        })
        .lua_context("creating path.rect")?,
        "rect",
    )?;
    make(
        lua.create_function(|_, points: Vec<f64>| {
            if points.len() < 6 || points.len() % 2 != 0 {
                return Err(mlua::Error::runtime("path.polygon: give it x, y pairs for three points or more, as { x1, y1, x2, y2, x3, y3 }"));
            }
            let mut path = BezPath::new();
            for (i, xy) in points.chunks_exact(2).enumerate() {
                let point = (xy[0], xy[1]);
                if i == 0 { path.move_to(point) } else { path.line_to(point) }
            }
            path.close_path();
            Ok(LuaPath(Arc::new(path)))
        })
        .lua_context("creating path.polygon")?,
        "polygon",
    )?;
    make(
        lua.create_function(|_, data: String| {
            BezPath::from_svg(&data).map(|path| LuaPath(Arc::new(path))).map_err(|e| mlua::Error::runtime(format!("path.svg: that isn't SVG path data: {e}")))
        })
        .lua_context("creating path.svg")?,
        "svg",
    )?;
    Ok(api)
}
