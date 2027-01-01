//! Host-only Luau APIs for `host.luau`: live resources for the keyboard half, image fitting so the
//! keyboard only ever decodes small PNGs, and what's playing.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};

use anyhow::{Context, Result, ensure};
use glassdeck_luau::failed_reading::FailedReadings;
use glassdeck_luau::{LiveName, LuaResultExt, MAX_LIVE_RESOURCE_BYTES, Print};
use image::{ImageFormat, ImageReader, Limits};
use image::imageops::FilterType;
use mlua::{Lua, Table, Value};

use glassdeck_platform::media::{Asked, Media, MediaAction};

use crate::net::Wake;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Larger than any widget can be, so a script asking for more has made a mistake.
const MAX_FIT_SIDE: u32 = 2048;
/// The most a picture may be before it's resized: a small file can hold a huge one.
const MAX_PICTURE_SIDE: u32 = 4096;

/// One widget's live resources not yet handed to the Link; the latest per name wins.
pub type LiveOutbox = Rc<RefCell<BTreeMap<String, Vec<u8>>>>;

/// `live.put(name, png)` and `live.clear(name)`.
pub fn live_api(lua: &Lua, outbox: &LiveOutbox) -> Result<Table> {
    let api = lua.create_table().lua_context("creating live")?;
    let putting = Rc::clone(outbox);
    let put = lua
        .create_function(move |_, (name, png): (String, mlua::LuaString)| {
            let name = checked(&name, &png.as_bytes()).map_err(|e| mlua::Error::runtime(format!("live.put: {e:#}")))?;
            putting.borrow_mut().insert(name.as_str().to_owned(), png.as_bytes().to_vec());
            Ok(())
        })
        .lua_context("creating live.put")?;
    let clearing = Rc::clone(outbox);
    let clear = lua
        .create_function(move |_, name: String| {
            let name = LiveName::parse(&name).map_err(|e| mlua::Error::runtime(format!("live.clear: {e:#}")))?;
            clearing.borrow_mut().insert(name.as_str().to_owned(), Vec::new());
            Ok(())
        })
        .lua_context("creating live.clear")?;
    api.set("put", put).lua_context("filling live")?;
    api.set("clear", clear).lua_context("filling live")?;
    Ok(api)
}

/// What the keyboard will accept: a live name, a PNG, within the size limit.
fn checked(name: &str, png: &[u8]) -> Result<LiveName> {
    let name = LiveName::parse(name)?;
    ensure!(png.starts_with(PNG_SIGNATURE), "{} isn't a PNG; image.fit makes one", name.as_str());
    ensure!(png.len() <= MAX_LIVE_RESOURCE_BYTES, "{} is {} bytes, over the {MAX_LIVE_RESOURCE_BYTES} limit; image.fit makes it smaller", name.as_str(), png.len());
    Ok(name)
}

/// How `image.fit` and `image.fill` resize.
#[derive(Clone, Copy)]
enum Resize {
    /// Within w x h, keeping the shape
    Fit,
    /// Exactly w x h, keeping the shape by cropping the middle
    Fill,
}

/// `image.fit(bytes, w, h)` and `image.fill(bytes, w, h)`: a PNG or JPEG resized, as a PNG.
pub fn image_api(lua: &Lua) -> Result<Table> {
    let api = lua.create_table().lua_context("creating image")?;
    for (name, how) in [("fit", Resize::Fit), ("fill", Resize::Fill)] {
        let function = lua
            .create_function(move |lua, (bytes, w, h): (mlua::LuaString, u32, u32)| {
                let png = resize(&bytes.as_bytes(), w, h, how).map_err(|e| mlua::Error::runtime(format!("image.{name}: {e:#}")))?;
                lua.create_string(png)
            })
            .lua_context(&format!("creating image.{name}"))?;
        api.set(name, function).lua_context("filling image")?;
    }
    Ok(api)
}

/// What the media player didn't do for one script, on its way from the watcher's thread to that script's output.
pub struct MediaRefusals {
    asking: Asking,
    arrived: Receiver<String>,
}

#[derive(Clone)]
struct Asking {
    refused: Sender<String>,
    wake: Option<Wake>,
}

impl Asking {
    fn ask(&self, action: MediaAction) -> Asked {
        let Self { refused, wake } = self.clone();
        let refused = move |why| {
            // The script may be gone by now.
            let _ = refused.send(format!("media.{}: {why}", action.name()));
            if let Some(wake) = wake {
                wake();
            }
        };
        Asked { action, refused: Box::new(refused) }
    }
}

impl MediaRefusals {
    pub fn new(wake: Option<Wake>) -> Self {
        let (refused, arrived) = channel();
        Self { asking: Asking { refused, wake }, arrived }
    }

    fn handle(&self) -> Asking {
        self.asking.clone()
    }

    pub fn print_arrived(&self, print: &Print) {
        self.arrived.try_iter().for_each(|refusal| print(refusal));
    }
}

/// `media.current()`: nil when nothing is playing or paused, else
/// `{ title, artist, album, playing, track, cover?, position?, duration? }`. `track` changes with the track.
/// A reading that fails is nil, and `print` hears why.
/// What a player refuses to do is for `refusals`.
pub fn media_api(lua: &Lua, media: &Media, refusals: &MediaRefusals, print: Print) -> Result<Table> {
    let api = lua.create_table().lua_context("creating media")?;
    let reading = media.clone();
    let covers = FailedReadings::new(Rc::clone(&print));
    let failed = FailedReadings::new(print);
    let current = lua
        .create_function(move |lua, ()| {
            let Some(now) = failed.value("media.current", reading.now_playing()) else { return Ok(Value::Nil) };
            let track = lua.create_table()?;
            track.set("title", now.track.title)?;
            track.set("artist", now.track.artist)?;
            track.set("album", now.track.album)?;
            track.set("playing", now.playing)?;
            track.set("track", now.track_number)?;
            if let Some(cover) = covers.value("media.current", now.cover) {
                track.set("cover", lua.create_string(cover.as_slice())?)?;
            }
            if let Some(timeline) = now.timeline {
                track.set("position", timeline.position)?;
                track.set("duration", timeline.duration)?;
            }
            Ok(Value::Table(track))
        })
        .lua_context("creating media.current")?;
    api.set("current", current).lua_context("filling media")?;
    for action in [MediaAction::PlayPause, MediaAction::Next, MediaAction::Previous] {
        let name = action.name();
        let controls = media.clone();
        let refusals = refusals.handle();
        let call = lua
            .create_function(move |_, ()| controls.send(refusals.ask(action)).map_err(|e| mlua::Error::runtime(format!("media.{name}: {e:#}"))))
            .lua_context(&format!("creating media.{name}"))?;
        api.set(name, call).lua_context(&format!("installing media.{name}"))?;
    }
    Ok(api)
}

fn resize(bytes: &[u8], w: u32, h: u32, how: Resize) -> Result<Vec<u8>> {
    ensure!((1..=MAX_FIT_SIDE).contains(&w) && (1..=MAX_FIT_SIDE).contains(&h), "each side must be from 1 to {MAX_FIT_SIDE} pixels, not {w}x{h}");
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().context("reading the image")?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MAX_PICTURE_SIDE), Some(MAX_PICTURE_SIDE));
    reader.limits(limits);
    let image = reader.decode().with_context(|| format!("decoding the image (PNG or JPEG, up to {MAX_PICTURE_SIDE} on each side)"))?;
    let fitted = match how {
        Resize::Fit => image.resize(w, h, FilterType::Triangle),
        Resize::Fill => image.resize_to_fill(w, h, FilterType::Triangle),
    };
    let mut png = Vec::new();
    fitted.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).context("encoding the PNG")?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn a_refusal_wakes_and_reaches_only_the_script_that_asked() {
        let woken = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&woken);
        let asked = MediaRefusals::new(Some(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        })));
        let other = MediaRefusals::new(None);
        (asked.handle().ask(MediaAction::Next).refused)("the player rejected the command".into());
        let printed = |refusals: &MediaRefusals| {
            let lines = Rc::new(RefCell::new(Vec::new()));
            let heard = Rc::clone(&lines);
            refusals.print_arrived(&(Rc::new(move |line| heard.borrow_mut().push(line)) as Print));
            lines.take()
        };
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        assert!(printed(&other).is_empty());
        assert_eq!(printed(&asked), ["media.next: the player rejected the command"]);
        assert!(printed(&asked).is_empty());
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([0, 200, 0, 255])).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn fit_keeps_the_shape_within_the_box() {
        assert!(resize(&png(MAX_PICTURE_SIDE, 1), 100, 100, Resize::Fit).is_ok());
        assert!(resize(&png(MAX_PICTURE_SIDE + 1, 1), 100, 100, Resize::Fit).is_err());
        let fitted = image::load_from_memory(&resize(&png(400, 200), 100, 100, Resize::Fit).unwrap()).unwrap();
        assert_eq!((fitted.width(), fitted.height()), (100, 50));
        let filled = image::load_from_memory(&resize(&png(400, 200), 100, 100, Resize::Fill).unwrap()).unwrap();
        assert_eq!((filled.width(), filled.height()), (100, 100));
        assert!(resize(&png(4, 4), 0, 10, Resize::Fit).is_err());
        assert!(resize(b"not an image", 10, 10, Resize::Fit).is_err());
    }

    #[test]
    fn live_put_takes_only_named_pngs_and_the_latest_wins() {
        let lua = Lua::new();
        let outbox: LiveOutbox = Rc::default();
        lua.globals().set("live", live_api(&lua, &outbox).unwrap()).unwrap();
        lua.globals().set("first", lua.create_string(png(2, 2)).unwrap()).unwrap();
        lua.globals().set("second", lua.create_string(png(3, 3)).unwrap()).unwrap();
        lua.load(r#"live.put("cover", first); live.put("cover", second)"#).exec().unwrap();
        assert_eq!(outbox.borrow()["cover"], png(3, 3));
        lua.load(r#"live.clear("cover")"#).exec().unwrap();
        assert!(outbox.borrow()["cover"].is_empty());
        assert!(lua.load(r#"live.put("cover", "jpeg bytes")"#).exec().is_err());
        assert!(lua.load(r#"live.put("a/b", first)"#).exec().is_err());
    }
}
