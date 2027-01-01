//! What an AI sees.

use base64::Engine;
use glassdeck_api::{AppliedPackage, AppliedTheme};
use glassdeck_layout::key_id::KeyId;
use glassdeck_layout::keymap::Keymap;
use glassdeck_layout::{Layout, Variant};
use glassdeck_package::content_hash;
use image::{Rgb, RgbImage};

use super::writing::{with_ai, write};
use super::*;

const DARK: [u8; 3] = [0x0d, 0x0f, 0x13];
const PANEL: (u32, u32) = (1920, 1080);

/// Fills itself with its `fill` option.
const FILLED: [(&str, &str); 2] = [
    ("config.luau", "option(\"fill\", \"Fill\", field.color(color.hex(\"#ff0000\")))\noption(\"level\", \"Level\", field.range(0.5, 0, 1))\n"),
    (
        "keyboard.luau",
        "local fill = color.hex(\"#000000\")
script.on_options(function(options)
    fill = options.fill
    script.redraw()
end)
script.on_draw(function(ui: Ui)
    ui:rect({ offset = ui.size / 2, pivot = 0.5, size = ui.size, fill = fill })
end)
",
    ),
];

/// A key is red, and green while it's held.
const PRESSABLE: &str = "
local down = false
script.actions.play.on_pressed(function() down = true keyboard.send(keyboard.keys.F24) script.redraw() end)
script.actions.play.on_released(function() down = false script.redraw() end)
script.actions.play.on_draw(function(_, ui)
    ui:rect({ offset = ui.size / 2, pivot = 0.5, size = ui.size, fill = color.hex(if down then \"#00ff00\" else \"#ff0000\") })
end)
";

/// A picture with the text beside it.
pub(super) struct Seen {
    pub(super) picture: RgbImage,
    pub(super) about: Value,
}

impl Seen {
    pub(super) fn size(&self) -> (u32, u32) {
        assert_eq!((self.about["width"].as_u64(), self.about["height"].as_u64()), (Some(self.picture.width().into()), Some(self.picture.height().into())));
        self.picture.dimensions()
    }

    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        self.picture.get_pixel(x, y).0
    }

    fn middle(&self) -> [u8; 3] {
        self.at(self.picture.width() / 2, self.picture.height() / 2)
    }

    fn count(&self, like: [u8; 3]) -> usize {
        self.picture.pixels().filter(|pixel| near(pixel.0, like)).count()
    }

    pub(super) fn logged(&self, from: &str, kind: &str, text: &str) -> bool {
        self.about["log"].as_array().unwrap().iter().any(|line| line["from"] == from && line["kind"] == kind && line["text"].as_str().unwrap().contains(text))
    }
}

pub(super) fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 24)
}

pub(super) fn differing(a: &RgbImage, b: &RgbImage) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    a.pixels().zip(b.pixels()).filter(|(a, b)| !near(a.0, b.0)).count()
}

async fn see(ai: &mut Ai, tool: &str, arguments: Value) -> Result<Seen, String> {
    let answer = ai.ask("tools/call", json!({ "name": tool, "arguments": arguments })).await;
    if let Some(message) = answer["error"]["message"].as_str() {
        return Err(message.to_owned());
    }
    let content = &answer["result"]["content"];
    if answer["result"]["isError"] == true {
        return Err(content[0]["text"].as_str().unwrap().to_owned());
    }
    assert_eq!((&content[0]["type"], &content[1]["type"]), (&"image".into(), &"text".into()));
    let bytes = base64::engine::general_purpose::STANDARD.decode(content[0]["data"].as_str().unwrap()).unwrap();
    let format = image::ImageFormat::from_mime_type(content[0]["mimeType"].as_str().unwrap()).unwrap();
    let picture = image::load_from_memory_with_format(&bytes, format).unwrap().to_rgb8();
    Ok(Seen { picture, about: serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap() })
}

pub(super) async fn picture(ai: &mut Ai, arguments: Value) -> Result<Seen, String> {
    see(ai, "picture", arguments).await
}

pub(super) async fn key_area(ai: &mut Ai, arguments: Value) -> Result<Seen, String> {
    see(ai, "keyboard_picture", arguments).await
}

/// A sample in `into` with some of its files replaced.
pub(super) fn changed_sample(into: &Path, sample: &str, files: &[(&str, &str)]) -> String {
    let id = add_sample(into, sample);
    for (name, text) in files {
        write(&into.join(&id).join(name), text);
    }
    id
}

/// A background of one still picture or video, whose manifest has `details`.
fn add_background(into: &Path, name: &str, details: &Value) -> PathBuf {
    let folder = into.join(format!("background.local.user.{name}"));
    let manifest = json!({ "format": 1, "id": format!("local.user.{name}"), "title": name, "version": "1.0.0", "type": "background", "details": details });
    write(&folder.join("manifest.json"), manifest.to_string());
    folder
}

pub(super) fn add_image(into: &Path, name: &str, color: [u8; 3]) -> String {
    let folder = add_background(into, name, &json!({ "format": 2, "content": "image", "file": "image.png" }));
    RgbImage::from_pixel(PANEL.0, PANEL.1, Rgb(color)).save(folder.join("image.png")).unwrap();
    crate::check::project::name_of(&folder)
}

fn add_video(into: &Path, name: &str) -> String {
    let folder = add_background(into, name, &Value::Null);
    let original = Path::new(REPO).join("crates/glassdeck-convert/testdata/hidden-details.mp4");
    let settings = glassdeck_convert::EncodeSettings { bitrate: 8_000_000 };
    let converted = folder.join("video.mp4");
    let convert = move || glassdeck_convert::spec_video(&original, &converted, settings, glassdeck_convert::video::Cut::WHOLE, &|_| {}).unwrap();
    let format = std::thread::spawn(convert).join().unwrap().format;
    let mut details = serde_json::to_value(format).unwrap();
    details.as_object_mut().unwrap().extend([("format".to_owned(), json!(1)), ("content".to_owned(), json!("video")), ("file".to_owned(), json!("video.mp4"))]);
    add_background(into, name, &details);
    crate::check::project::name_of(&folder)
}

#[test]
fn an_ai_sees_a_widget_at_the_size_and_with_the_options_it_asks_for() {
    let room = Room::new("picture-widget");
    let filled = changed_sample(&room.library(), "widgets/clock", &FILLED);
    with_ai(&room, async |ai| {
        let own = picture(ai, json!({ "target": filled })).await.unwrap();
        assert_eq!((own.size(), own.middle()), ((320, 160), [255, 0, 0]));
        let asked = picture(ai, json!({ "target": filled, "width": 640, "height": 256, "options": { "fill": "#0000ff" } })).await.unwrap();
        assert_eq!((asked.size(), asked.middle(), asked.at(2, 128)), ((640, 256), [0, 0, 255], [0, 0, 255]));
        let small = picture(ai, json!({ "target": filled, "width": 160, "seconds": 0 })).await.unwrap();
        assert_eq!((small.size(), small.middle()), ((160, 160), [255, 0, 0]));
    });
}

#[test]
fn an_ai_sees_a_package_that_is_only_in_its_project_folder() {
    let room = Room::new("picture-project");
    let filled = changed_sample(&room.project(), "widgets/clock", &FILLED);
    let folder = room.project().join(&filled);
    let before = (writing::bytes_of(&room.library()), writing::bytes_of(&room.project()));
    with_ai(&room, async |ai| {
        let seen = picture(ai, json!({ "target": folder })).await.unwrap();
        assert_eq!((seen.size(), seen.middle()), ((320, 160), [255, 0, 0]));
        assert!(picture(ai, json!({ "target": filled })).await.is_err_and(|e| e.contains("the library has no")));
        assert!(picture(ai, json!({ "target": room.project() })).await.is_err_and(|e| e.contains("isn't one package's folder")));
    });
    assert_eq!(before, (writing::bytes_of(&room.library()), writing::bytes_of(&room.project())));
    assert_eq!(fs::read_dir(room.folder.join("scratch")).unwrap().count(), 0, "a picture leaves files behind");
}

#[test]
fn an_ai_sees_every_kind_of_background_as_big_as_the_key_area() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("picture-background", native);
    let canvas = add_sample(&room.library(), "canvases/gradient");
    let image = add_image(&room.library(), "photo", [200, 40, 90]);
    let video = add_video(&room.library(), "film");
    with_ai(&room, async |ai| {
        for id in [&canvas, &video] {
            let seen = picture(ai, json!({ "target": id })).await.unwrap();
            assert_eq!(seen.size(), PANEL, "{id}");
            assert!(seen.count([0, 0, 0]) < 1920 * 1080 / 2, "{id} is black");
            assert_eq!(seen.about["log"], json!([]), "{id}");
        }
        let seen = picture(ai, json!({ "target": image, "keys": [{ "key": "J" }] })).await.unwrap();
        assert!(seen.size() == PANEL && near(seen.middle(), [200, 40, 90]));
        assert!(seen.about["notes"][0].as_str().unwrap().contains("doesn't get key presses"));
    });
}

/// The app answers on threads it uses again, for an import after a picture and the other way round.
#[test]
fn a_picture_of_a_video_and_the_recycle_bin_work_on_the_same_thread() {
    let room = Room::new("picture-thread");
    let target = add_video(&room.library(), "film");
    let asked: glassdeck_mcp::PictureRequest = serde_json::from_value(json!({ "target": target })).unwrap();
    crate::picture::picture(&asked, &room.folders()).unwrap();
    trash::os_limited::list().unwrap();
    crate::picture::picture(&asked, &room.folders()).unwrap();
}

#[test]
fn an_ai_sees_a_canvas_at_the_moment_it_asks_for() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("picture-moment", native);
    let canvas = add_sample(&room.library(), "canvases/lava-lamp");
    with_ai(&room, async |ai| {
        let first = picture(ai, json!({ "target": canvas, "seconds": 0 })).await.unwrap();
        let later = picture(ai, json!({ "target": canvas, "seconds": 2 })).await.unwrap();
        assert!(differing(&first.picture, &later.picture) > 1000);
    });
}

#[test]
fn an_ai_sees_a_key_effect_on_keys_that_are_held_and_let_go() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("picture-effect", native);
    let ripple = add_sample(&room.library(), "effects/ripple");
    let sparkle = add_sample(&room.library(), "effects/sparkle");
    with_ai(&room, async |ai| {
        for effect in [ripple, sparkle] {
            let idle = picture(ai, json!({ "target": effect, "keys": [] })).await.unwrap();
            let changed = |seen: &Seen, columns: std::ops::Range<u32>| {
                columns.flat_map(|x| (0..PANEL.1).map(move |y| (x, y))).filter(|(x, y)| !near(seen.at(*x, *y), idle.at(*x, *y))).count()
            };
            let usual = picture(ai, json!({ "target": effect })).await.unwrap();
            assert!(changed(&usual, 0..PANEL.0) > 100, "{effect} shows nothing on J");
            let sides = picture(ai, json!({ "target": effect, "keys": [{ "key": "Escape" }, { "key": "Backspace" }] })).await.unwrap();
            assert!(changed(&sides, 0..400) > 50 && changed(&sides, 1500..1920) > 50, "{effect} misses a held key");
            assert_eq!(changed(&sides, 800..1000), 0, "{effect} draws where no key is held");
            let fading = picture(ai, json!({ "target": effect, "keys": [{ "key": "J", "up_at": 0.1 }], "seconds": 0.2 })).await.unwrap();
            assert!(changed(&fading, 0..PANEL.0) > 50, "{effect} is gone as soon as the key is up");
            let gone = picture(ai, json!({ "target": effect, "keys": [{ "key": "J", "up_at": 0.1 }], "seconds": 2 })).await.unwrap();
            assert_eq!(changed(&gone, 0..PANEL.0), 0, "{effect} stays after the key is up");
        }
    });
}

#[test]
fn an_ai_sees_every_key_of_a_key_set_and_the_ones_it_holds() {
    let room = Room::new("picture-keys");
    let media = add_sample(&room.library(), "key-sets/media");
    let script = fs::read_to_string(room.library().join(&media).join("keyboard.luau")).unwrap();
    let pressable = changed_sample(&room.project(), "key-sets/media", &[("keyboard.luau", &format!("{script}{PRESSABLE}"))]);
    let pressable = room.project().join(pressable);
    with_ai(&room, async |ai| {
        let all = picture(ai, json!({ "target": media })).await.unwrap();
        assert_eq!(all.about["log"], json!([]));
        let (w, h) = all.size();
        let drawn = |area: (u32, u32)| (0..w / 3).flat_map(|x| (0..h / 2).map(move |y| (x, y))).filter(|(x, y)| all.at(area.0 + x, area.1 + y).iter().all(|c| *c > 120)).count();
        for area in (0..2).flat_map(|row| (0..3).map(move |column| (column * w / 3, row * h / 2))) {
            assert!(drawn(area) > 40, "no key at {area:?}");
        }
        let (red, green) = ([255, 0, 0], [0, 255, 0]);
        let up = picture(ai, json!({ "target": pressable })).await.unwrap();
        assert!(up.count(red) > 1000 && up.count(green) == 0);
        let down = picture(ai, json!({ "target": pressable, "keys": [{ "key": "play" }] })).await.unwrap();
        assert!(down.count(green) > 1000 && down.count(red) == 0);
        let let_go = picture(ai, json!({ "target": pressable, "keys": [{ "key": "play", "up_at": 0.1 }] })).await.unwrap();
        assert!(let_go.count(red) > 1000 && let_go.count(green) == 0);
    });
}

#[test]
fn an_ai_reads_what_the_scripts_printed_and_the_error_that_stopped_one() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("picture-log", native);
    let fails = "\nscript.every(0.05, function()\n    print(\"about to fail\")\n    error(\"no more\")\nend)\n";
    let failing = |sample: &str| {
        let script = fs::read_to_string(Path::new(REPO).join("content").join(sample).join("keyboard.luau")).unwrap();
        changed_sample(&room.library(), sample, &[("keyboard.luau", &format!("{script}{fails}"))])
    };
    let widget = failing("widgets/clock");
    write(&room.library().join(&widget).join("host.luau"), "print(\"from the PC\")\nscript.every(0.05, function() error(\"host failed\") end)\n");
    let (effect, keys, canvas) = (failing("effects/sparkle"), failing("key-sets/media"), failing("canvases/audio-spectrum"));
    with_ai(&room, async |ai| {
        for (id, seconds) in [(&widget, 0.3), (&effect, 0.3), (&keys, 0.3), (&canvas, 0.3)] {
            let seen = picture(ai, json!({ "target": id, "seconds": seconds })).await.unwrap();
            assert!(seen.logged(id, "print", "about to fail"), "{:#}", seen.about);
            assert!(seen.logged(id, "error", "no more"), "{:#}", seen.about);
            assert_eq!(seen.about["log"].as_array().unwrap().iter().filter(|line| line["text"].as_str().unwrap().contains("no more")).count(), 1, "{:#}", seen.about);
            if *id == widget {
                assert!(seen.logged(id, "print", "from the PC") && seen.logged(id, "error", "host failed"), "{:#}", seen.about);
                assert!(seen.picture.pixels().any(|pixel| pixel.0 != DARK), "the widget's error isn't in the picture");
            }
            if *id == canvas {
                assert!(seen.count([0, 0, 0]) < 1920 * 1080 / 2, "the keyboard's own background isn't there");
            }
        }
    });
}

#[test]
fn an_ai_is_told_why_a_package_cant_be_built() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("picture-broken", native);
    let broken = |sample: &str, name: &str, file: &str, text: &str| {
        let folder = room.project().join(name);
        copy(&Path::new(REPO).join("content").join(sample), &folder);
        write(&folder.join(file), text);
        folder
    };
    let canvas = broken("canvases/gradient", "canvas", "canvas.slang", "import glassdeck;\n\nfloat broken( { return nope; }\n");
    let effect = broken("effects/ripple", "effect", "effect.slang", "import glassdeck;\nfloat broken( { return nope; }\n");
    let manifest = broken("widgets/clock", "manifest", "manifest.json", "{\n  \"format\": 1,\n  \"title\" \n}");
    let config = broken("widgets/clock", "config", "config.luau", "local a: any = nil\nprint(a.b)\n");
    let missing = broken("widgets/clock", "missing", "notes.txt", "");
    fs::remove_file(missing.join("keyboard.luau")).unwrap();
    let image = add_background(&room.project(), "gone", &json!({ "format": 2, "content": "image", "file": "image.png" }));
    with_ai(&room, async |ai| {
        for (folder, why) in [(canvas, "unexpected"), (effect, "unexpected"), (manifest, "expected"), (config, "index nil"), (missing, "keyboard.luau"), (image, "image.png")] {
            let refused = picture(ai, json!({ "target": folder })).await.map(|_| ()).unwrap_err();
            assert!(refused.contains(why) && refused.contains("Run `check`"), "{refused}");
        }
    });
}

#[test]
fn an_ai_is_told_what_is_allowed_when_it_asks_for_something_else() {
    let room = Room::new("picture-refused");
    let filled = changed_sample(&room.library(), "widgets/clock", &FILLED);
    let media = add_sample(&room.library(), "key-sets/media");
    add_layer(&room.library(), "music", &empty_layer("Music"));
    let effect = add_sample(&room.library(), "effects/sparkle");
    with_ai(&room, async |ai| {
        let made = ai.call("make", json!({ "folder": room.project(), "kind": "controller", "title": "Games" })).await.unwrap();
        let controller = room.project().join(made["id"].as_str().unwrap());
        for (asked, allowed) in [
            (json!({ "target": controller }), "`test_controller` runs one"),
            (json!({ "target": filled, "options": { "colour": "#fff" } }), "the package has fill, level"),
            (json!({ "target": filled, "options": { "level": 2 } }), "a number from 0 to 1"),
            (json!({ "target": filled, "options": { "fill": "red" } }), "#ff8800"),
            (json!({ "target": media, "options": { "fill": "#fff" } }), "the package has no options"),
            (json!({ "target": media, "keys": [{ "key": "J" }] }), "It has mute, next, play, prev, vol_down, vol_up"),
            (json!({ "target": effect, "keys": [{ "key": "KC_J" }] }), "KC_J isn't a key id: write J"),
            (json!({ "target": effect, "keys": [{ "key": "key:500" }] }), "such as F7"),
            (json!({ "target": effect, "keys": [{ "key": "Pause" }] }), "has no Pause"),
            (json!({ "target": effect, "keys": [{ "key": "J", "down_at": 1 }] }), "the run ends at 0.2"),
            (json!({ "target": effect, "keys": [{ "key": "J", "down_at": -1 }] }), "seconds from the start"),
            (json!({ "target": effect, "keys": [{ "key": "J" }, { "key": "J", "down_at": 0.1 }] }), "already down"),
            (json!({ "target": filled, "width": 100 }), "from 160 x 80 to 640 x 256"),
            (json!({ "target": media, "width": 100 }), "only a widget"),
            (json!({ "target": filled, "seconds": 10.5 }), "0 to 10 seconds"),
            (json!({ "target": filled, "seconds": -1 }), "0 to 10 seconds"),
            (json!({ "target": "widget.local.user.nope" }), "the library has no"),
            (json!({ "target": "layer.local.user.music", "width": 100 }), "only a widget"),
        ] {
            let refused = picture(ai, asked.clone()).await.map(|_| ()).unwrap_err();
            assert!(refused.contains(allowed), "{asked} says {refused}");
        }
    });
}

#[test]
fn a_background_shows_the_file_its_manifest_names_and_a_wrong_manifest_shows_none() {
    let room = Room::new("picture-file-names");
    let photo = add_image(&room.library(), "photo", PHOTO);
    let folder = room.library().join(&photo);
    fs::rename(folder.join("image.png"), folder.join("sunset.png")).unwrap();
    add_background(&room.library(), "photo", &json!({ "format": 2, "content": "image", "file": "sunset.png" }));
    RgbImage::from_pixel(PANEL.0, PANEL.1, Rgb(OTHER_PHOTO)).save(folder.join("image.png")).unwrap();
    let video = add_video(&room.library(), "clip");
    let manifest = room.library().join(&video).join("manifest.json");
    let mut wrong: Value = serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    wrong["details"]["width"] = json!(1280);
    write(&manifest, wrong.to_string());
    with_ai(&room, async |ai| {
        assert!(near(picture(ai, json!({ "target": photo })).await.unwrap().middle(), PHOTO));
        let refused = picture(ai, json!({ "target": video })).await.map(|_| ()).unwrap_err();
        assert!(refused.contains(&video) && refused.contains("`check`"), "{refused}");
    });
}

#[test]
fn a_script_in_a_picture_gets_no_secret_and_sends_no_key() {
    let room = Room::new("picture-secret");
    let secretive = changed_sample(&room.library(), "widgets/clock", &[
        ("config.luau", "secret(\"token\", \"Token\")\n"),
        ("keyboard.luau", "script.on_draw(function(ui: Ui)\n    ui:text(\"hi\", {})\nend)\n"),
        ("host.luau", "script.on_options(function(options)\n    print(`the token is {options.token}`)\nend)\n"),
    ]);
    let script = fs::read_to_string(Path::new(REPO).join("content/key-sets/media/keyboard.luau")).unwrap();
    let sending = changed_sample(&room.library(), "key-sets/media", &[("keyboard.luau", &format!("{script}{PRESSABLE}"))]);
    f24_went_down();
    with_ai(&room, async |ai| {
        let seen = picture(ai, json!({ "target": secretive })).await.unwrap();
        assert!(seen.logged(&secretive, "print", "the token is nil"), "{:#}", seen.about);
        let refused = picture(ai, json!({ "target": secretive, "options": { "token": "x" } })).await.map(|_| ()).unwrap_err();
        assert!(refused.contains("token is a secret"), "{refused}");
        let held = picture(ai, json!({ "target": sending, "keys": [{ "key": "play" }] })).await.unwrap();
        assert_eq!(held.about["log"], json!([]), "sending is allowed, and goes nowhere");
        assert!(!f24_went_down(), "the PC got the key");
    });
}

/// Whether the key was pressed on this PC since the last call.
fn f24_went_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F24};
    // SAFETY: it only reads the key's state.
    unsafe { GetAsyncKeyState(VK_F24.0.into()) != 0 }
}

pub(super) const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const PHOTO: [u8; 3] = [200, 40, 90];
const OTHER_PHOTO: [u8; 3] = [20, 120, 140];
pub(super) const MEDIA: &str = "key_set.local.user.media";

/// The left, top, width and height of the key with this id.
fn key(id: &str) -> [u32; 4] {
    let at = KeyId::parse(id).unwrap().position(Variant::Ansi).unwrap();
    let rect = Layout::new(Variant::Ansi).keys[at];
    [rect.x, rect.y, rect.width, rect.height].map(|side| side as u32)
}

impl Seen {
    pub(super) fn on_key(&self, id: &str) -> [u8; 3] {
        let [x, y, w, h] = key(id);
        self.at(x + w / 2, y + h * 3 / 4)
    }

    fn key(&self, id: &str) -> RgbImage {
        let [x, y, w, h] = key(id);
        image::imageops::crop_imm(&self.picture, x, y, w, h).to_image()
    }
}

/// A layer called `name` with the media set's play action on `key`.
pub(super) fn play_on(key: &str, name: &str) -> Value {
    layer(name, &json!({ MEDIA: {} }), &json!({ key: { "set": MEDIA, "id": "play", "type": "action" } }))
}

/// The media keys, with a play key that is red, and green while held.
pub(super) fn add_pressable(into: &Path) {
    let script = fs::read_to_string(Path::new(REPO).join("content/key-sets/media/keyboard.luau")).unwrap();
    changed_sample(into, "key-sets/media", &[("keyboard.luau", &format!("{script}{PRESSABLE}"))]);
}

/// A room with a photo behind a red widget at the top left, and play on F7, as last applied.
fn applied_room(name: &str, native: PathBuf) -> Room {
    let room = Room::with_checkers(name, native);
    let photo = add_image(&room.library(), "photo", PHOTO);
    add_image(&room.library(), "other", OTHER_PHOTO);
    let filled = changed_sample(&room.library(), "widgets/clock", &FILLED);
    add_pressable(&room.library());
    add_layer(&room.library(), "music", &play_on("F7", "Music"));
    apply(&room, json!({
        "format": 1,
        "background": { "package": photo },
        "widgets": [{ "package": filled, "x": 0, "y": 0, "w": 160, "h": 80 }],
        "stacks": { "base": [{ "layer": "layer.local.user.music" }] }
    }));
    room
}

pub(super) fn apply(room: &Room, theme: Value) {
    let mut packages = Vec::new();
    for entry in fs::read_dir(room.library()).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.join("manifest.json").is_file()) {
        packages.push(AppliedPackage { package: crate::check::project::name_of(&entry), content_hash: content_hash(&entry).unwrap(), on_keyboard: None });
    }
    *room.app.applied.lock().unwrap() = Some(AppliedSetup { theme: serde_json::from_value(theme).unwrap(), copies: AppliedTheme { packages }, problem: None });
}

#[test]
fn an_ai_is_told_when_the_library_changed_since_the_user_applied_it() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-changed", native);
    let clock = room.library().join("widget.local.user.clock/manifest.json");
    let mut manifest: Value = serde_json::from_str(&fs::read_to_string(&clock).unwrap()).unwrap();
    manifest["details"]["min"] = json!({ "w": 200, "h": 100 });
    write(&clock, manifest.to_string());
    add_layer(&room.library(), "music", &play_on("F8", "Music"));
    with_ai(&room, async |ai| {
        let seen = key_area(ai, json!({})).await.unwrap();
        assert_eq!(seen.about["notes"], json!([
            "widget.local.user.clock can't be 160 x 80: it can be from 200 x 100 to 640 x 256. Glassdeck can't apply it at that size",
            "layer.local.user.music changed since it was applied, so the keyboard still shows it as it was",
            "widget.local.user.clock changed since it was applied, so the keyboard still shows it as it was",
        ]));
        let named = key_area(ai, json!({ "widgets": [], "layers": [] })).await.unwrap();
        assert_eq!(named.about["notes"], json!([]));
    });
}

/// Right of every key's label and outside the key caps' middles, so only what is behind the keys shows.
const BEHIND_KEYS: (u32, u32) = (1700, 6);

#[test]
fn an_ai_sees_the_effect_over_the_background_and_widgets_and_keys_over_both() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-stack", native);
    let filled = "widget.local.user.clock";
    let [x, y, ..] = key("G");
    let widget = json!({ "package": filled, "x": x, "y": y, "w": 200, "h": 100, "options": { "fill": "#0000ff" } });
    add_layer(&room.library(), "on-widget", &play_on("H", "On the widget"));
    with_ai(&room, async |ai| {
        let ask = |effect: bool, widgets: Value, layers: Value| {
            let mut asked = json!({ "widgets": widgets, "layers": layers, "keys": [{ "key": "G" }] });
            if effect {
                asked["effect"] = json!({ "package": "effect.core.glassdeck.ring" });
            }
            asked
        };
        let plain = key_area(ai, ask(false, json!([]), json!([]))).await.unwrap();
        assert_eq!(plain.size(), PANEL);
        let ring = key_area(ai, ask(true, json!([]), json!([]))).await.unwrap();
        assert!(differing(&plain.key("G"), &ring.key("G")) > 200, "no effect over the background");
        assert_eq!(differing(&plain.key("Escape"), &ring.key("Escape")), 0);
        let under = key_area(ai, ask(false, json!([widget]), json!(["layer.local.user.on-widget"]))).await.unwrap();
        let over = key_area(ai, ask(true, json!([widget]), json!(["layer.local.user.on-widget"]))).await.unwrap();
        let [red, green, blue] = over.at(x + 4, y + 90);
        assert!(red < 40 && green < 40 && blue > 150, "the widget isn't there, darkened by the key over it: {:?}", (red, green, blue));
        assert!(near(over.on_key("H"), RED), "the key is under the widget: {:?}", over.on_key("H"));
        let widget_on_g = |seen: &Seen| image::imageops::crop_imm(&seen.picture, x + 8, y + 8, 80, 80).to_image();
        assert!(differing(&widget_on_g(&plain), &widget_on_g(&ring)) > 200, "the effect isn't where the widget goes");
        assert_eq!(differing(&widget_on_g(&under), &widget_on_g(&over)), 0, "the effect is over the widget");
    });
}

#[test]
fn an_ai_starts_from_what_the_user_applied_and_replaces_only_what_it_names() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-applied", native);
    add_sample(&room.library(), "effects/ripple");
    add_layer(&room.library(), "more", &play_on("J", "More"));
    let mut cover = play_on("F7", "Cover");
    cover["details"]["sub_layers"][0]["slots"]["F7"]["id"] = json!("mute");
    add_layer(&room.library(), "cover", &cover);
    apply(&room, json!({
        "format": 1,
        "background": { "package": "background.local.user.photo" },
        "effect": { "package": "effect.core.glassdeck.ring" },
        "widgets": [{ "package": "widget.local.user.clock", "x": 0, "y": 0, "w": 160, "h": 80, "options": { "fill": "#0000ff" } }],
        "stacks": { "base": [{ "layer": "layer.local.user.cover" }, { "layer": "layer.local.user.music", "priority": "high" }], "fn": [{ "layer": "layer.local.user.more" }] }
    }));
    with_ai(&room, async |ai| {
        let mut check = async |asked: Value, background: [u8; 3], widget: [u8; 3], f7: bool, fn_j: bool| {
            let holding = |key: &str| {
                let mut holding = asked.clone();
                holding["keys"] = json!([{ "key": key }]);
                holding
            };
            let (g, with_fn) = (key_area(ai, holding("G")).await.unwrap(), key_area(ai, holding("LeftFn")).await.unwrap());
            assert_eq!(g.about["notes"], json!([]));
            let (behind, corner) = (g.at(BEHIND_KEYS.0, BEHIND_KEYS.1), g.at(4, 40));
            assert!(near(behind, background) && near(corner, widget), "{asked}: {behind:?} {corner:?}");
            assert_eq!((near(g.on_key("F7"), RED), near(with_fn.on_key("J"), RED)), (f7, fn_j), "{asked}");
            assert!(differing(&g.key("G"), &with_fn.key("G")) > 200, "{asked}: no effect");
            g.key("G")
        };
        let ring = check(json!({}), PHOTO, BLUE, true, true).await;
        let ripple = check(json!({ "effect": { "package": "effect.local.user.ripple" } }), PHOTO, BLUE, true, true).await;
        assert!(differing(&ring, &ripple) > 200, "the effect stayed");
        check(json!({ "background": { "package": "background.local.user.other" } }), OTHER_PHOTO, BLUE, true, true).await;
        check(json!({ "widgets": [] }), PHOTO, PHOTO, true, true).await;
        check(json!({ "layers": [] }), PHOTO, BLUE, false, true).await;
        check(json!({ "layers": ["layer.local.user.cover", "layer.local.user.music"] }), PHOTO, BLUE, false, true).await;
        check(json!({ "fn_layers": [] }), PHOTO, BLUE, true, false).await;
        for (asked, told) in [
            (json!({ "background": { "package": "widget.local.user.clock" } }), "isn't the id of a background"),
            (json!({ "background": { "package": "background.local.user.nope" } }), "the library has no"),
            (json!({ "widgets": [{ "package": "widget.local.user.clock", "x": 1800, "y": 0, "w": 320, "h": 160 }] }), "1920 x 1080"),
            (json!({ "widgets": [{ "package": "widget.local.user.clock", "x": 0, "y": 0, "w": 32, "h": 16 }] }), "from 160 x 80"),
            (json!({ "layers": ["layer.local.user.nope"] }), "the library has no layer.local.user.nope"),
        ] {
            let refused = key_area(ai, asked).await.map(|_| ()).unwrap_err();
            assert!(refused.contains(told), "{refused}");
        }
    });
}

#[test]
fn an_ai_starts_from_empty_without_glassdeckd() {
    let room = Room::new("area-empty");
    with_ai(&room, async |ai| {
        let empty = key_area(ai, json!({ "start_from": "empty" })).await.unwrap();
        assert!(empty.size() == PANEL && near(empty.at(BEHIND_KEYS.0, BEHIND_KEYS.1), DARK));
        assert!(empty.key("J").pixels().any(|pixel| pixel.0.iter().all(|c| *c > 150)), "J has no label");
        let refused = key_area(ai, json!({})).await.map(|_| ()).unwrap_err();
        assert!(refused.contains("glassdeckd isn't running") && refused.contains("\"empty\""), "{refused}");
    });
}

#[test]
fn an_ai_sees_its_projects_packages_and_layers_before_the_librarys() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-project", native);
    changed_sample(&room.project(), "widgets/clock", &[("config.luau", &FILLED[0].1.replace("#ff0000", "#0000ff")), FILLED[1]]);
    add_layer(&room.project(), "music", &play_on("F2", "Music"));
    with_ai(&room, async |ai| {
        let library = key_area(ai, json!({})).await.unwrap();
        assert!(near(library.at(4, 40), RED) && near(library.on_key("F7"), RED) && !near(library.on_key("F2"), RED));
        let project = key_area(ai, json!({ "folder": room.project() })).await.unwrap();
        assert!(near(project.at(4, 40), BLUE) && near(project.on_key("F2"), RED) && !near(project.on_key("F7"), RED));
    });
}

#[test]
fn an_ai_sees_other_keys_while_fn_or_shift_is_held() {
    let room = Room::new("area-modifiers");
    add_pressable(&room.library());
    add_layer(&room.library(), "music", &play_on("F7", "Music"));
    add_layer(&room.library(), "more", &play_on("J", "More"));
    with_ai(&room, async |ai| {
        let mut held = async |keys: Value| key_area(ai, json!({ "start_from": "empty", "layers": ["layer.local.user.music"], "fn_layers": ["layer.local.user.more"], "keys": keys })).await.unwrap();
        let plain = held(json!([])).await;
        assert!(near(plain.on_key("F7"), RED) && !near(plain.on_key("J"), RED));
        let with_fn = held(json!([{ "key": "LeftFn" }])).await;
        assert!(!near(with_fn.on_key("F7"), RED) && near(with_fn.on_key("J"), RED));
        let keymap = Keymap::default_for(Variant::Ansi);
        let same = |layer: usize, shift: bool, id: &str| {
            let at = KeyId::parse(id).unwrap().position(Variant::Ansi).unwrap();
            keymap.label(0, at) == if shift { keymap.shifted_label(layer, at) } else { keymap.label(layer, at) }
        };
        for id in ["F1", "Digit1", "Comma", "K"] {
            assert_eq!(differing(&plain.key(id), &with_fn.key(id)) < 20, same(1, false, id), "{id} with Fn");
        }
        let shifted = held(json!([{ "key": "LeftShift" }])).await;
        for id in ["F1", "Digit1", "Comma", "K"] {
            assert_eq!(differing(&plain.key(id), &shifted.key(id)) < 20, same(0, true, id), "{id} with Shift");
        }
        let let_go = held(json!([{ "key": "LeftFn", "up_at": 0.1 }, { "key": "F7", "down_at": 0.15 }])).await;
        assert!(near(let_go.on_key("F7"), GREEN) && !near(let_go.on_key("J"), RED));
        let held_across_fn = json!([{ "key": "F7", "up_at": 0.1 }, { "key": "LeftFn", "down_at": 0.05, "up_at": 0.15 }]);
        let started_again = key_area(ai, json!({ "start_from": "empty", "layers": ["layer.local.user.music"], "keys": held_across_fn })).await.unwrap();
        assert!(near(started_again.on_key("F7"), RED), "the keyboard starts the set again, and it knows of no key: {:?}", started_again.on_key("F7"));
    });
}

/// A layer with three sub-layers of which the top one is off.
fn stacked() -> Value {
    let on = |id: &str| json!({ "set": MEDIA, "id": id, "type": "action" });
    let sub_layers = json!([
        { "name": "off", "type": "fixed", "on_by_default": false, "slots": { "F7": on("mute"), "F10": on("play") } },
        { "name": "higher", "type": "fixed", "on_by_default": true, "slots": { "F7": on("play") } },
        { "name": "lower", "type": "fixed", "on_by_default": true, "slots": { "F7": on("mute"), "F8": on("play") } }
    ]);
    layer_with("Stacked", &json!({ MEDIA: { "options": {} } }), &sub_layers)
}

#[test]
fn the_higher_of_two_sub_layers_that_are_on_has_the_key_and_one_that_is_off_shows_nothing() {
    let room = Room::new("area-sub-layers");
    add_pressable(&room.library());
    add_layer(&room.library(), "stacked", &stacked());
    with_ai(&room, async |ai| {
        let seen = key_area(ai, json!({ "start_from": "empty", "layers": ["layer.local.user.stacked"] })).await.unwrap();
        assert!(near(seen.on_key("F7"), RED), "higher has play on F7, over mute from lower and from the one that is off");
        assert!(near(seen.on_key("F8"), RED), "higher has nothing on F8, so lower shows");
        assert!(!near(seen.on_key("F10"), RED), "nothing shows from the one that is off");
    });
}

#[test]
fn a_key_that_no_sub_layer_has_shows_the_layer_below() {
    let room = Room::new("area-layer-below");
    add_pressable(&room.library());
    add_layer(&room.library(), "stacked", &stacked());
    add_layer(&room.library(), "below", &play_on("F9", "Below"));
    with_ai(&room, async |ai| {
        let mut on_f9 = async |layers: Value| key_area(ai, json!({ "start_from": "empty", "layers": layers })).await.unwrap().on_key("F9");
        assert!(!near(on_f9(json!(["layer.local.user.stacked"])).await, RED));
        assert!(near(on_f9(json!(["layer.local.user.stacked", "layer.local.user.below"])).await, RED));
    });
}

/// Each action prints the key it's on, as it draws and as it's pressed.
const NAMING: (&str, &str) = (
    "action(\"instead\", \"Instead\", { prevents_default = true })\naction(\"too\", \"Too\")\n",
    "for name, action in { instead = script.actions.instead, too = script.actions.too } do
    action.on_draw(function(key, ui) print(`{name} is on {key.id} called {key.label}`) end)
    action.on_pressed(function(key) print(`{name} pressed on {key.id} called {key.label}`) end)
end
",
);

#[test]
fn an_action_knows_the_id_and_label_of_the_key_it_is_on() {
    let room = Room::new("area-key-names");
    changed_sample(&room.library(), "key-sets/media", &[("config.luau", NAMING.0), ("keyboard.luau", NAMING.1)]);
    let action = |id: &str| json!({ "set": MEDIA, "id": id, "type": "action" });
    add_layer(&room.library(), "names", &layer("Names", &json!({ MEDIA: {} }), &json!({ "F7": action("instead"), "F8": action("too") })));
    with_ai(&room, async |ai| {
        let mut held = async |keys: Value| key_area(ai, json!({ "start_from": "empty", "layers": ["layer.local.user.names"], "fn_layers": ["layer.local.user.names"], "keys": keys })).await.unwrap();
        let keymap = Keymap::default_for(Variant::Ansi);
        let label = |layer: usize, id: &str| keymap.label(layer, KeyId::parse(id).unwrap().position(Variant::Ansi).unwrap());
        assert_ne!(label(0, "F7"), label(1, "F7"), "F7 is called something else with Fn");
        let plain = held(json!([{ "key": "F7" }, { "key": "F8" }])).await;
        let with_fn = held(json!([{ "key": "LeftFn" }, { "key": "F7", "down_at": 0.1 }, { "key": "F8", "down_at": 0.1 }])).await;
        for (seen, layer) in [(plain, 0), (with_fn, 1)] {
            for (name, id) in [("instead", "F7"), ("too", "F8")] {
                for does in ["is", "pressed"] {
                    let line = format!("{name} {does} on {id} called {}", label(layer, id));
                    assert!(seen.logged(MEDIA, "print", &line), "{line}: {:#}", seen.about);
                }
            }
        }
    });
}

#[test]
fn key_effects_and_canvases_read_the_id_of_a_pressed_key() {
    let Some(native) = native_for_tests() else { return };
    let room = Room::with_checkers("pressed-ids", native);
    let hears = "script.on_key(function(key, down) if down and key.id == keyboard.keys.PageUp then print(`heard {key.id}`) end end)\n";
    let effect = "script.on_draw_press(function(ui, press) print(`drew {press.key.id}`) end)\n";
    let effect = changed_sample(&room.library(), "effects/hue-clock", &[("keyboard.luau", &format!("{hears}{effect}"))]);
    let canvas = changed_sample(&room.library(), "canvases/gradient", &[]);
    let script = room.library().join(&canvas).join("keyboard.luau");
    write(&script, format!("{hears}{}", fs::read_to_string(&script).unwrap()));
    with_ai(&room, async |ai| {
        for (target, says) in [(&effect, vec!["heard PageUp", "drew PageUp"]), (&canvas, vec!["heard PageUp"])] {
            let seen = picture(ai, json!({ "target": target, "keys": [{ "key": "PageUp" }, { "key": "J" }] })).await.unwrap();
            for line in says {
                assert!(seen.about["log"].to_string().contains(line), "{line}: {:#}", seen.about);
            }
            assert!(!seen.about["log"].to_string().contains("heard J"));
        }
    });
}

#[test]
fn an_ai_reads_that_the_keys_of_a_broken_layer_couldnt_be_drawn() {
    let room = Room::new("area-broken-layer");
    add_sample(&room.library(), "key-sets/media");
    add_layer(&room.library(), "music", &layer("Music", &json!({ MEDIA: {} }), &json!({ "F7": { "set": MEDIA, "id": "nope", "type": "visual" } })));
    with_ai(&room, async |ai| {
        let refused = key_area(ai, json!({ "start_from": "empty", "layers": ["layer.local.user.music"] })).await.map(|_| ()).unwrap_err();
        assert!(refused.contains("couldn't draw the keys") && refused.contains("nope"), "{refused}");
    });
}

#[test]
fn an_ai_reads_the_error_of_a_key_set_that_fn_hides_at_once() {
    let room = Room::new("area-hidden-error");
    for script in ["script.actions.play.on_pressed(function() error(\"no more\") end)", "error(\"no more\")"] {
        changed_sample(&room.library(), "key-sets/media", &[("keyboard.luau", script)]);
        add_layer(&room.library(), "music", &play_on("F7", "Music"));
        with_ai(&room, async |ai| {
            let seen = key_area(ai, json!({ "start_from": "empty", "layers": ["layer.local.user.music"], "keys": [{ "key": "F7" }, { "key": "LeftFn" }] })).await.unwrap();
            assert!(seen.logged(MEDIA, "error", "no more"), "{script}: {:#}", seen.about);
        });
    }
}

#[test]
fn an_ai_sees_a_controlled_layer_only_when_it_turns_it_on() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-controlled", native);
    add_layer(&room.library(), "game", &play_on("F3", "Game"));
    apply(&room, json!({
        "format": 1,
        "background": { "package": "background.local.user.photo" },
        "stacks": { "base": [{ "layer": "layer.local.user.game", "controlled": true }, { "layer": "layer.local.user.music" }] }
    }));
    with_ai(&room, async |ai| {
        let off = key_area(ai, json!({})).await.unwrap();
        assert!(!near(off.on_key("F3"), RED) && near(off.on_key("F7"), RED));
        let on = key_area(ai, json!({ "controlled_on": ["layer.local.user.game"] })).await.unwrap();
        assert!(near(on.on_key("F3"), RED) && near(on.on_key("F7"), RED));
        let refused = key_area(ai, json!({ "controlled_on": ["layer.local.user.music"] })).await.map(|_| ()).unwrap_err();
        assert!(refused.contains("they are layer.local.user.game"), "{refused}");
    });
}

#[test]
fn an_ai_sees_only_the_area_it_asks_for_in_full_detail() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-part", native);
    with_ai(&room, async |ai| {
        let whole = key_area(ai, json!({})).await.unwrap();
        let part = key_area(ai, json!({ "area": { "x": 100, "y": 20, "w": 700, "h": 200 } })).await.unwrap();
        assert_eq!(part.size(), (700, 200));
        assert!(differing(&part.picture, &image::imageops::crop_imm(&whole.picture, 100, 20, 700, 200).to_image()) < 200);
        for wrong in [json!({ "x": 0, "y": 0, "w": 0, "h": 5 }), json!({ "x": 1900, "y": 0, "w": 21, "h": 5 }), json!({ "x": 4_294_967_295_u32, "y": 0, "w": 2, "h": 5 })] {
            let refused = key_area(ai, json!({ "area": wrong })).await.map(|_| ()).unwrap_err();
            assert!(refused.contains("1920 x 1080"), "{refused}");
        }
    });
}

#[test]
fn an_ai_is_told_what_the_picture_leaves_out_or_the_keyboard_would_refuse() {
    let Some(native) = native_for_tests() else { return };
    let room = applied_room("area-stream", native);
    apply(&room, json!({ "format": 1, "background": { "package": "background.local.user.photo" }, "stream": "desk" }));
    with_ai(&room, async |ai| {
        let under = key_area(ai, json!({})).await.unwrap();
        assert!(near(under.at(BEHIND_KEYS.0, BEHIND_KEYS.1), PHOTO));
        assert_eq!(under.about["notes"], json!(["the live stream desk is left out, so you see the background under it"]));
        let own = key_area(ai, json!({ "background": { "package": "background.local.user.other" } })).await.unwrap();
        assert_eq!(own.about["notes"], json!([]));
        let widget = |x: u32, fill: &str| json!({ "package": "widget.local.user.clock", "x": x, "y": 0, "w": 320, "h": 160, "options": { "fill": fill } });
        let overlapping = key_area(ai, json!({ "widgets": [widget(0, "#ff0000"), widget(100, "#0000ff")] })).await.unwrap();
        assert!(near(overlapping.at(4, 40), RED) && near(overlapping.at(104, 6), BLUE), "the later widget isn't on top");
        assert!(overlapping.about["notes"][1].as_str().unwrap().contains("can't apply widgets that overlap"), "{:#}", overlapping.about);
    });
}

#[test]
fn two_pictures_asked_for_at_once_both_arrive() {
    let room = Room::new("area-two");
    let filled = changed_sample(&room.library(), "widgets/clock", &FILLED);
    with_ai(&room, async |ai| {
        let mut other = Ai::start(room.connection_file()).await;
        let (one, two) = tokio::join!(key_area(ai, json!({ "start_from": "empty", "seconds": 0.5 })), picture(&mut other, json!({ "target": filled, "seconds": 0.5 })));
        assert_eq!((one.unwrap().size(), two.unwrap().middle()), (PANEL, RED));
    });
}

#[test]
fn the_guide_explains_both_picture_tools() {
    let guide = fs::read_to_string(Path::new(REPO).join("docs/guides/ai.md")).unwrap();
    let start = guide.find("## Seeing what it made").unwrap();
    let section = guide[start..].split("\n## ").next().unwrap();
    for told in ["`picture` runs", "`keyboard_picture` shows", "up to 10 seconds", "reach the internet", "never get your secrets", "last applied", "hold Fn or Shift", "Controlled layers", "live stream", "Without glassdeckd"] {
        assert!(section.contains(told), "nothing on {told}");
    }
}
