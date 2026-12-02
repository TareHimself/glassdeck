//! `sprite`: a PNG sheet cut into equal cells, made once with `sprite.new` and drawn a cell at a time
//! with `ui:sprite`. Cells are read left to right, then top to bottom, and counted from 1.

use std::rc::Rc;

use anyhow::Result;
use glassdeck_luau::{LuaResultExt, ResourceRef, resource_of};
use glassdeck_package::Resource;
use mlua::{AnyUserData, Lua, Table, UserData, UserDataFields, Value};

use crate::draw::check_picture_size;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Reads a packaged resource's bytes.
pub type ReadPackaged = Rc<dyn Fn(&Resource) -> Result<Vec<u8>>>;

/// A packaged PNG, `columns` by `rows` cells of `cell` pixels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sheet {
    pub resource: ResourceRef,
    pub cell: (u32, u32),
    pub columns: u32,
    pub rows: u32,
}

impl Sheet {
    pub fn size(&self) -> (u32, u32) {
        (self.columns * self.cell.0, self.rows * self.cell.1)
    }

    /// Which column and row cell `index` is in, counting from 0.
    pub fn place_of(&self, index: u32) -> (u32, u32) {
        (index % self.columns, index / self.columns)
    }
}

/// What `sprite.new` makes: its sheet, of which only the first `cells` cells are drawn.
pub struct Sprite {
    pub sheet: Sheet,
    cells: u32,
}

impl Sprite {
    /// The cell to draw, counting from 0, for `cell` counting from 1: floored, and wrapped so a counter
    /// that keeps going up loops.
    pub fn index(&self, cell: f64) -> Result<u32, String> {
        if !cell.is_finite() {
            return Err(format!("cell {cell} isn't a number it can use"));
        }
        Ok((cell.floor() - 1.0).rem_euclid(f64::from(self.cells)) as u32 % self.cells)
    }
}

impl UserData for Sprite {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("cells", |_, sprite| Ok(sprite.cells));
    }
}

/// The width and height a PNG's header gives, if it's a PNG.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.strip_prefix(PNG_SIGNATURE)?;
    let field = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    (header.get(4..8)? == b"IHDR").then_some(())?;
    Some((field(8)?, field(12)?))
}

/// A number from a script that's a whole number of at least 1.
fn count(value: Value, what: &str) -> mlua::Result<u32> {
    let number = match value {
        Value::Integer(n) => n as f64,
        Value::Number(n) => n,
        other => return Err(mlua::Error::runtime(format!("sprite.new: {what} should be a number, not {}", other.type_name()))),
    };
    if number.fract() != 0.0 || !(1.0..=f64::from(u32::MAX)).contains(&number) {
        return Err(mlua::Error::runtime(format!("sprite.new: {what} should be a whole number of at least 1, not {number}")));
    }
    Ok(number as u32)
}

/// Refuses keys of `table` that aren't `allowed`, so a misspelt option isn't silently ignored.
fn only(table: &Table, what: &str, allowed: &[&str]) -> mlua::Result<()> {
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair?;
        let named = match &key {
            Value::String(name) => name.to_str().ok().map(|name| name.to_owned()),
            _ => None,
        };
        if !named.as_deref().is_some_and(|name| allowed.contains(&name)) {
            let shown = named.unwrap_or_else(|| format!("{key:?}"));
            return Err(mlua::Error::runtime(format!("sprite.new: {what} has no option {shown}; it takes {}", allowed.join(", "))));
        }
    }
    Ok(())
}

fn new_sprite(read: &ReadPackaged, sheet: &AnyUserData, options: &Table) -> mlua::Result<Sprite> {
    let fail = |why: String| mlua::Error::runtime(format!("sprite.new: {why}"));
    let resource = resource_of(sheet)?;
    let ResourceRef::Packaged(packaged) = &resource else {
        return Err(fail(format!("{resource} is a live resource, which can't be a sprite sheet")));
    };
    if !packaged.name.as_str().to_ascii_lowercase().ends_with(".png") {
        return Err(fail(format!("{resource} isn't a .png")));
    }
    let bytes = read(packaged).map_err(|e| fail(format!("reading {resource}: {e:#}")))?;
    let (width, height) = png_size(&bytes).ok_or_else(|| fail(format!("{resource} isn't a PNG")))?;
    check_picture_size(width, height).map_err(|e| fail(format!("{resource}: {e:#}")))?;

    only(options, "its options", &["cell", "cells"])?;
    let cell: Table = match options.get::<Value>("cell")? {
        Value::Table(cell) => cell,
        _ => return Err(fail("give it the cell size, as { cell = { w = 64, h = 64 } }".into())),
    };
    only(&cell, "cell", &["w", "h"])?;
    let (w, h) = (count(cell.get("w")?, "cell.w")?, count(cell.get("h")?, "cell.h")?);
    if width % w != 0 || height % h != 0 {
        return Err(fail(format!("{resource} is {width}x{height}, which isn't a whole number of {w}x{h} cells")));
    }
    let (columns, rows) = (width / w, height / h);
    let all = columns * rows;
    let cells = match options.get::<Value>("cells")? {
        Value::Nil => all,
        given => count(given, "cells")?,
    };
    if cells > all {
        return Err(fail(format!("{resource} has room for {all} cells, not {cells}")));
    }
    Ok(Sprite { sheet: Sheet { resource, cell: (w, h), columns, rows }, cells })
}

/// The `sprite` table: `sprite.new(sheet, options)`, reading sheets with `read`.
pub fn sprite_api(lua: &Lua, read: ReadPackaged) -> Result<Table> {
    let api = lua.create_table().lua_context("creating sprite")?;
    let new = lua
        .create_function(move |_, (sheet, options): (AnyUserData, Table)| new_sprite(&read, &sheet, &options))
        .lua_context("creating sprite.new")?;
    api.set("new", new).lua_context("installing sprite.new")?;
    Ok(api)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet_png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend([0, 0, 0, 13]);
        bytes.extend(b"IHDR");
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    #[test]
    fn a_png_header_gives_its_size() {
        assert_eq!(png_size(&sheet_png(256, 64)), Some((256, 64)));
        assert_eq!(png_size(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0"), None);
        assert_eq!(png_size(b"GIF89a"), None);
        let mut not_first = sheet_png(1, 1);
        not_first[12..16].copy_from_slice(b"IDAT");
        assert_eq!(png_size(&not_first), None);
    }

    fn sprite(cells: u32) -> Sprite {
        let resource = ResourceRef::Live(glassdeck_luau::LiveName::parse("sheet").unwrap());
        Sprite { sheet: Sheet { resource, cell: (8, 8), columns: 4, rows: 2 }, cells }
    }

    #[test]
    fn cells_count_from_1_and_wrap() {
        let six = sprite(6);
        for (cell, index) in [(1.0, 0), (6.0, 5), (7.0, 0), (0.0, 5), (-1.0, 4), (2.9, 1), (13.0, 0), (1e300, 0)] {
            let got = six.index(cell).unwrap();
            assert!(got < 6, "{cell} gave {got}");
            if cell < 1e300 {
                assert_eq!(got, index, "{cell}");
            }
        }
        for unusable in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(six.index(unusable).is_err(), "{unusable}");
        }
    }

    #[test]
    fn a_cell_is_found_left_to_right_then_down() {
        let sheet = sprite(8).sheet;
        assert_eq!(sheet.size(), (32, 16));
        assert_eq!([0, 3, 4, 7].map(|index| sheet.place_of(index)), [(0, 0), (3, 0), (0, 1), (3, 1)]);
    }
}
