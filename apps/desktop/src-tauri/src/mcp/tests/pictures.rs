//! What an AI sees.

use base64::Engine;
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
script.keys.play.on_pressed(function() down = true script.send(\"KC_F24\") script.redraw() end)
script.keys.play.on_released(function() down = false script.redraw() end)
script.keys.play.on_draw(function(_, ui)
    ui:rect({ offset = ui.size / 2, pivot = 0.5, size = ui.size, fill = color.hex(if down then \"#00ff00\" else \"#ff0000\") })
end)
";

/// A picture with the text beside it.
struct Seen {
    picture: RgbImage,
    about: Value,
}

impl Seen {
    fn size(&self) -> (u32, u32) {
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

    fn logged(&self, from: &str, kind: &str, text: &str) -> bool {
        self.about["log"].as_array().unwrap().iter().any(|line| line["from"] == from && line["kind"] == kind && line["text"].as_str().unwrap().contains(text))
    }
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 24)
}

fn differing(a: &RgbImage, b: &RgbImage) -> usize {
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

async fn picture(ai: &mut Ai, arguments: Value) -> Result<Seen, String> {
    see(ai, "picture", arguments).await
}

/// A sample in `into` with some of its files replaced.
fn changed_sample(into: &Path, sample: &str, files: &[(&str, &str)]) -> String {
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

fn add_image(into: &Path, name: &str, color: [u8; 3]) -> String {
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
    let format = std::thread::spawn(convert).join().unwrap();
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
        let seen = picture(ai, json!({ "target": image, "keys": [{ "key": "KC_J" }] })).await.unwrap();
        assert!(seen.size() == PANEL && near(seen.middle(), [200, 40, 90]));
        assert!(seen.about["notes"][0].as_str().unwrap().contains("doesn't hear keys"));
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
            let sides = picture(ai, json!({ "target": effect, "keys": [{ "key": "KC_ESCAPE" }, { "key": "KC_BACKSPACE" }] })).await.unwrap();
            assert!(changed(&sides, 0..400) > 50 && changed(&sides, 1500..1920) > 50, "{effect} misses a held key");
            assert_eq!(changed(&sides, 800..1000), 0, "{effect} draws where no key is held");
            let fading = picture(ai, json!({ "target": effect, "keys": [{ "key": "KC_J", "up_at": 0.1 }], "seconds": 0.2 })).await.unwrap();
            assert!(changed(&fading, 0..PANEL.0) > 50, "{effect} is gone as soon as the key is up");
            let gone = picture(ai, json!({ "target": effect, "keys": [{ "key": "KC_J", "up_at": 0.1 }], "seconds": 2 })).await.unwrap();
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
    let effect = add_sample(&room.library(), "effects/sparkle");
    with_ai(&room, async |ai| {
        let made = ai.call("make", json!({ "folder": room.project(), "kind": "controller", "title": "Games" })).await.unwrap();
        let controller = room.project().join(made["id"].as_str().unwrap());
        for (asked, allowed) in [
            (json!({ "target": controller }), "a widget, a background, a key effect or a key set"),
            (json!({ "target": filled, "options": { "colour": "#fff" } }), "the package has fill, level"),
            (json!({ "target": filled, "options": { "level": 2 } }), "a number from 0 to 1"),
            (json!({ "target": filled, "options": { "fill": "red" } }), "#ff8800"),
            (json!({ "target": media, "options": { "fill": "#fff" } }), "the package has no options"),
            (json!({ "target": media, "keys": [{ "key": "KC_J" }] }), "It has mute, next, play, prev, vol_down, vol_up"),
            (json!({ "target": effect, "keys": [{ "key": "KC_NOPE" }] }), "KC_F7"),
            (json!({ "target": effect, "keys": [{ "key": "key:500" }] }), "key:0 to key:"),
            (json!({ "target": effect, "keys": [{ "key": "KC_J", "down_at": 1 }] }), "the picture is taken at 0.2"),
            (json!({ "target": effect, "keys": [{ "key": "KC_J", "down_at": -1 }] }), "seconds from the start"),
            (json!({ "target": effect, "keys": [{ "key": "KC_J" }, { "key": "KC_J", "down_at": 0.1 }] }), "already down"),
            (json!({ "target": filled, "width": 100 }), "from 160 x 80 to 640 x 256"),
            (json!({ "target": media, "width": 100 }), "only a widget"),
            (json!({ "target": filled, "seconds": 10.5 }), "0 to 10 seconds"),
            (json!({ "target": filled, "seconds": -1 }), "0 to 10 seconds"),
            (json!({ "target": "widget.local.user.nope" }), "the library has no"),
            (json!({ "target": "music" }), "a widget, a background, a key effect or a key set"),
        ] {
            let refused = picture(ai, asked.clone()).await.map(|_| ()).unwrap_err();
            assert!(refused.contains(allowed), "{asked} says {refused}");
        }
    });
}

#[test]
fn a_background_shows_the_file_its_manifest_names_and_a_wrong_manifest_shows_none() {
    let room = Room::new("picture-file-names");
    let photo = add_image(&room.library(), "photo", [200, 40, 90]);
    let folder = room.library().join(&photo);
    fs::rename(folder.join("image.png"), folder.join("sunset.png")).unwrap();
    add_background(&room.library(), "photo", &json!({ "format": 2, "content": "image", "file": "sunset.png" }));
    RgbImage::from_pixel(PANEL.0, PANEL.1, Rgb([20, 120, 140])).save(folder.join("image.png")).unwrap();
    let video = add_video(&room.library(), "clip");
    let manifest = room.library().join(&video).join("manifest.json");
    let mut wrong: Value = serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    wrong["details"]["width"] = json!(1280);
    write(&manifest, wrong.to_string());
    with_ai(&room, async |ai| {
        assert!(near(picture(ai, json!({ "target": photo })).await.unwrap().middle(), [200, 40, 90]));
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
