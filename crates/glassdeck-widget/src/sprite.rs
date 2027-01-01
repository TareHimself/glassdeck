//! `sprite`: a `.sprite.json` resource's frames. `sprite.auto` plays them by their delays at the time the
//! script gives; `sprite.manual` leaves picking a frame, and asking for redraws, to the script. Frames
//! count from 1, and times are in seconds.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use glassdeck_luau::{LuaResultExt, PackageResources, ResourceRef, resource_of};
use glassdeck_package::{Resource, SpriteLayout, SpriteSheet, SpriteSheetName};
use mlua::{AnyUserData, Lua, Table, UserData, UserDataFields, UserDataMethods};

use crate::draw::{check_picture_size, picture_size};

/// One part of a sprite: a packaged picture of `columns` by `rows` cells of `cell` pixels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sheet {
    pub resource: ResourceRef,
    pub cell: (u32, u32),
    pub columns: u32,
    pub rows: u32,
    /// A board's: each cell is a pixel in from the corner of a slot this big, its edge copied round it
    pub slot: Option<(u32, u32)>,
}

impl Sheet {
    pub fn size(&self) -> (u32, u32) {
        let (w, h) = self.slot.unwrap_or(self.cell);
        (self.columns * w, self.rows * h)
    }

    /// Where cell `index`'s top left is in the picture.
    pub fn cell_at(&self, index: u32) -> (u32, u32) {
        let (column, row) = self.place_of(index);
        match self.slot {
            Some((w, h)) => (column * w + 1, row * h + 1),
            None => (column * self.cell.0, row * self.cell.1),
        }
    }

    /// Which column and row cell `index` is in, counting from 0.
    pub fn place_of(&self, index: u32) -> (u32, u32) {
        (index % self.columns, index / self.columns)
    }
}

/// A sprite's parts, and when each frame ends.
pub struct Frames {
    parts: Vec<Sheet>,
    layout: SpriteLayout,
    /// In ms from the start of a loop, one for each frame
    ends: Vec<u64>,
}

impl Frames {
    fn new(parts: Vec<Sheet>, layout: SpriteLayout) -> Self {
        let ends = layout.delays.iter().scan(0, |end, &ms| {
            *end += u64::from(ms);
            Some(*end)
        });
        Self { ends: ends.collect(), parts, layout }
    }

    fn count(&self) -> u32 {
        self.layout.frames()
    }

    fn duration_ms(&self) -> u64 {
        *self.ends.last().expect("a sprite has a frame")
    }

    /// The part frame `index` (from 0) is in, and its cell there.
    pub fn cell(&self, index: u32) -> (Sheet, u32) {
        let (part, column, row) = self.layout.place_of(index);
        let sheet = &self.parts[part];
        (sheet.clone(), row * sheet.columns + column)
    }

    /// Frame `n` (from 1), wrapped so a counter that keeps going up loops, as an index from 0.
    fn index(&self, n: f64) -> Result<u32, String> {
        if !n.is_finite() {
            return Err(format!("the frame must be a finite number, not {n}"));
        }
        let count = self.count();
        Ok((n.floor() - 1.0).rem_euclid(f64::from(count)) as u32 % count)
    }

    fn delay_seconds(&self, n: f64) -> Result<f64, String> {
        Ok(f64::from(self.layout.delays[self.index(n)? as usize]) / 1000.0)
    }

    /// Where `seconds` falls in a loop, in ms.
    fn place_in_loop(&self, seconds: f64) -> Result<f64, String> {
        if !seconds.is_finite() {
            return Err(format!("the time must be a finite number, not {seconds}"));
        }
        Ok((seconds * 1000.0).rem_euclid(self.duration_ms() as f64))
    }

    /// The frame (from 0) shown at `at` ms into a loop. `hint` is tried first, then the frame after it.
    fn frame_at(&self, at: f64, hint: usize) -> usize {
        let start = |frame: usize| if frame == 0 { 0.0 } else { self.ends[frame - 1] as f64 };
        let holds = |frame: usize| start(frame) <= at && at < self.ends[frame] as f64;
        let next = (hint + 1) % self.ends.len();
        if holds(hint) {
            hint
        } else if holds(next) {
            next
        } else {
            self.ends.partition_point(|&end| end as f64 <= at).min(self.ends.len() - 1)
        }
    }
}

/// What `sprite.auto` makes: it plays by its delays.
pub struct Sprite {
    pub frames: Rc<Frames>,
    /// The frame the last lookup found, tried first by the next
    cursor: Cell<usize>,
}

impl Sprite {
    /// The frame (from 0) shown `seconds` in, and how long until the next one.
    pub fn at(&self, seconds: f64) -> Result<(u32, Duration), String> {
        let at = self.frames.place_in_loop(seconds)?;
        let frame = self.frames.frame_at(at, self.cursor.get());
        self.cursor.set(frame);
        let left = (self.frames.ends[frame] as f64 - at).max(0.0);
        Ok((frame as u32, Duration::from_secs_f64(left / 1000.0)))
    }
}

/// What `sprite.manual` makes: the script picks each frame.
pub struct ManualSprite {
    pub frames: Rc<Frames>,
}

impl ManualSprite {
    pub fn index(&self, frame: f64) -> Result<u32, String> {
        self.frames.index(frame)
    }
}

fn add_common<T: 'static, M: UserDataMethods<T>>(methods: &mut M, frames: fn(&T) -> &Frames) {
    methods.add_method("delay", move |_, sprite, n: f64| frames(sprite).delay_seconds(n).map_err(mlua::Error::runtime));
}

fn add_common_fields<T: 'static, F: UserDataFields<T>>(fields: &mut F, frames: fn(&T) -> &Frames) {
    fields.add_field_method_get("frames", move |_, sprite| Ok(frames(sprite).count()));
    fields.add_field_method_get("duration", move |_, sprite| Ok(frames(sprite).duration_ms() as f64 / 1000.0));
}

impl UserData for Sprite {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        add_common_fields(fields, |sprite: &Self| &sprite.frames);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        add_common(methods, |sprite: &Self| &sprite.frames);
        methods.add_method("frame", |_, sprite, seconds: f64| sprite.at(seconds).map(|(frame, _)| frame + 1).map_err(mlua::Error::runtime));
        methods.add_method("reset", |_, sprite, seconds: Option<f64>| {
            let at = sprite.frames.place_in_loop(seconds.unwrap_or(0.0)).map_err(mlua::Error::runtime)?;
            let frame = sprite.frames.ends.partition_point(|&end| end as f64 <= at).min(sprite.frames.ends.len() - 1);
            sprite.cursor.set(frame);
            Ok(())
        });
    }
}

impl UserData for ManualSprite {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        add_common_fields(fields, |sprite: &Self| &sprite.frames);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        add_common(methods, |sprite: &Self| &sprite.frames);
    }
}

/// Reads a `.sprite.json` and its parts' headers.
fn read_frames(resources: &PackageResources, handle: &AnyUserData) -> Result<Frames> {
    let resource = resource_of(handle).map_err(|e| anyhow::anyhow!("{e}"))?;
    let ResourceRef::Packaged(packaged) = &resource else { anyhow::bail!("{resource} is a live resource, not a sprite") };
    let sheet_name = SpriteSheetName::of(packaged.name.clone()).map_err(|_| anyhow::anyhow!("{resource} isn't a .sprite.json"))?;
    let sheet = SpriteSheet::parse(&(resources.reader)(packaged)?).with_context(|| resource.to_string())?;
    let parts = sheet_name
        .parts(|part| {
            let part = Resource { kind: packaged.kind, name: part };
            if !resources.files.contains(&part) {
                return Ok(None);
            }
            let (width, height) = picture_size(&(resources.reader)(&part)?).with_context(|| part.to_string())?;
            check_picture_size(width, height).with_context(|| part.to_string())?;
            Ok(Some((part, (width, height))))
        })
        .collect::<Result<Vec<_>>>()?;
    let layout = sheet.layout(&parts.iter().map(|(_, size)| *size).collect::<Vec<_>>()).with_context(|| resource.to_string())?;
    let sheets = parts
        .into_iter()
        .zip(&layout.grids)
        .map(|((part, _), &(columns, rows))| Sheet { resource: ResourceRef::Packaged(part), cell: layout.cell, columns, rows, slot: sheet.slot })
        .collect();
    Ok(Frames::new(sheets, layout))
}

/// The `sprite` table: `sprite.auto(resource)` and `sprite.manual(resource)`.
pub fn sprite_api(lua: &Lua, resources: PackageResources) -> Result<Table> {
    let resources = Rc::new(resources);
    let api = lua.create_table().lua_context("creating sprite")?;
    let read = Rc::clone(&resources);
    let auto = lua
        .create_function(move |_, handle: AnyUserData| {
            let frames = read_frames(&read, &handle).map_err(|e| mlua::Error::runtime(format!("sprite.auto: {e:#}")))?;
            Ok(Sprite { frames: Rc::new(frames), cursor: Cell::new(0) })
        })
        .lua_context("creating sprite.auto")?;
    let manual = lua
        .create_function(move |_, handle: AnyUserData| {
            let frames = read_frames(&resources, &handle).map_err(|e| mlua::Error::runtime(format!("sprite.manual: {e:#}")))?;
            Ok(ManualSprite { frames: Rc::new(frames) })
        })
        .lua_context("creating sprite.manual")?;
    api.set("auto", auto).lua_context("installing sprite.auto")?;
    api.set("manual", manual).lua_context("installing sprite.manual")?;
    Ok(api)
}

/// The sprite a script handed `ui:sprite`: `Ok` for an auto one, `Err` for a manual one.
pub fn which(handle: &AnyUserData) -> mlua::Result<Result<mlua::UserDataRef<Sprite>, mlua::UserDataRef<ManualSprite>>> {
    if let Ok(auto) = handle.borrow::<Sprite>() {
        return Ok(Ok(auto));
    }
    handle.borrow::<ManualSprite>().map(Err).map_err(|_| mlua::Error::runtime("ui:sprite: expected a sprite from sprite.auto or sprite.manual"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(delays: &[u32]) -> Frames {
        let resource = ResourceRef::Live(glassdeck_luau::LiveName::parse("sheet").unwrap());
        let count = delays.len() as u32;
        let layout = SpriteLayout { cell: (8, 8), grids: vec![(count, 1)], delays: delays.to_vec() };
        Frames::new(vec![Sheet { resource, cell: (8, 8), columns: count, rows: 1, slot: None }], layout)
    }

    #[test]
    fn frames_count_from_1_and_wrap() {
        let six = frames(&[10; 6]);
        for (n, index) in [(1.0, 0), (6.0, 5), (7.0, 0), (0.0, 5), (-1.0, 4), (2.9, 1), (13.0, 0)] {
            assert_eq!(six.index(n).unwrap(), index, "{n}");
        }
        assert!(six.index(1e300).unwrap() < 6);
        for unusable in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(six.index(unusable).is_err(), "{unusable}");
        }
    }

    #[test]
    fn a_time_finds_its_frame_and_how_long_it_has_left() {
        let sprite = Sprite { frames: Rc::new(frames(&[100, 40, 40, 1000])), cursor: Cell::new(0) };
        let at = |seconds: f64| sprite.at(seconds).map(|(frame, left)| (frame, (left.as_secs_f64() * 1000.0).round() as u32)).unwrap();
        assert_eq!(at(0.0), (0, 100));
        assert_eq!(at(0.1), (1, 40));
        assert_eq!(at(0.15), (2, 30));
        assert_eq!(at(0.5), (3, 680));
        assert_eq!(at(1.18), (0, 100), "loops");
        assert_eq!(at(-0.03), (3, 30), "before the start is the end of a loop");
        assert_eq!(at(0.139), (1, 1), "a jump back still finds it");
        assert!(sprite.at(f64::NAN).is_err());
    }

    #[test]
    fn the_cursor_only_speeds_lookups_up() {
        let frames = frames(&[30, 10, 50, 10, 20]);
        let ends = frames.ends.clone();
        for hint in 0..ends.len() {
            for at in 0..frames.duration_ms() {
                let at = at as f64;
                let expected = ends.iter().position(|&end| end as f64 > at).unwrap();
                assert_eq!(frames.frame_at(at, hint), expected, "{at} ms from {hint}");
            }
        }
    }

    #[test]
    fn a_frame_is_found_in_its_part() {
        let resource = |n: &str| ResourceRef::Live(glassdeck_luau::LiveName::parse(n).unwrap());
        let layout = SpriteLayout { cell: (8, 8), grids: vec![(2, 2), (2, 1)], delays: vec![10; 6] };
        let parts = vec![
            Sheet { resource: resource("a"), cell: (8, 8), columns: 2, rows: 2, slot: None },
            Sheet { resource: resource("b"), cell: (8, 8), columns: 2, rows: 1, slot: None },
        ];
        let frames = Frames::new(parts, layout);
        let found = [0, 3, 4, 5].map(|i| {
            let (sheet, cell) = frames.cell(i);
            (sheet.resource == resource("a"), cell)
        });
        assert_eq!(found, [(true, 0), (true, 3), (false, 0), (false, 1)]);
    }
}
