//! What each of a package's scripts is typed by. The checks and the app's language servers share it.

use std::path::Path;
use std::sync::LazyLock;

use anyhow::Result;
use glassdeck_luau::standard::Standard;
use glassdeck_luau_check::{LuauFile, definitions};
use glassdeck_messages::{Half, Problem};
use glassdeck_package::{BRIDGE_SCRIPT, EFFECT_SOURCE, HOST_SCRIPT, OPTIONS_SCRIPT, PackageType, ResourceKind, ResourceTree, folder_resources, read_script, resource_definitions};

static STANDARD: LazyLock<String> = LazyLock::new(|| Standard::All.definitions());
static REPEATABLE: LazyLock<String> = LazyLock::new(|| Standard::Repeatable.definitions());

/// A background's: it has no files of its own.
const NO_RESOURCES: &str = "export type KeyboardResources = {}\nexport type HostResources = {}\n";
const NO_FORWARDED_OPTIONS: &str = "declare extern type OptionsEvent with\nend\n";
const ANY_INPUTS: &str = "declare inputs: any\n";
const ANY_OPTIONS: &str = "export type Options = any\n\nexport type Changed = any\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Keyboard,
    Host,
    Options,
    Bridge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Keyboard {
    Widget,
    Effect,
    Canvas { inputs: String },
    ShaderEffect { inputs: String },
}

/// What each half's script hears from the other: `bridge.luau`'s messages, and on the keyboard the
/// options, if they're forwarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HalfTypes {
    keyboard_messages: String,
    host_messages: String,
    forwarded_options: &'static str,
}

impl HalfTypes {
    /// There are no messages without a `bridge.luau`, or if it has problems. Every script is None if it's
    /// missing or blank. The options are only forwarded without a `host.luau` to take them.
    pub fn of(bridge: Option<&str>, options: Option<&str>, host: Option<&str>) -> Self {
        let messages = bridge.and_then(|source| glassdeck_messages::parse(source).ok()).unwrap_or_default();
        let forwarded = options.is_some() && host.is_none();
        Self {
            keyboard_messages: glassdeck_messages::definitions(&messages, Half::Keyboard),
            host_messages: glassdeck_messages::definitions(&messages, Half::Host),
            forwarded_options: if forwarded { definitions::FORWARDED_OPTIONS } else { NO_FORWARDED_OPTIONS },
        }
    }
}

pub fn message_problems(bridge: Option<&str>) -> Vec<Problem> {
    bridge.and_then(|source| glassdeck_messages::parse(source).err()).unwrap_or_default()
}

/// The types made from one package, kept in memory. The API's are built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptTypes {
    keyboard: Keyboard,
    options: String,
    halves: HalfTypes,
    resources: String,
}

impl ScriptTypes {
    pub(crate) fn canvas(inputs: String, options: String, halves: HalfTypes) -> Self {
        Self { keyboard: Keyboard::Canvas { inputs }, options, halves, resources: NO_RESOURCES.into() }
    }

    pub(crate) fn shader_effect(inputs: String, options: String, halves: HalfTypes) -> Self {
        Self { keyboard: Keyboard::ShaderEffect { inputs }, options, halves, resources: NO_RESOURCES.into() }
    }

    pub(crate) fn widget(options: String, halves: HalfTypes, folder: &Path) -> Self {
        Self { keyboard: Keyboard::Widget, options, halves, resources: widget_resources(folder).0 }
    }

    pub(crate) fn effect(options: String, halves: HalfTypes, folder: &Path) -> Self {
        Self { keyboard: Keyboard::Effect, options, halves, resources: widget_resources(folder).0 }
    }

    /// For a package that hasn't worked yet: its inputs and options can be anything, so using them
    /// isn't an error.
    pub fn untyped(package: PackageType, folder: &Path) -> Result<Self> {
        let read = |name| read_script(folder, name);
        let halves = HalfTypes::of(read(BRIDGE_SCRIPT)?.as_deref(), read(OPTIONS_SCRIPT)?.as_deref(), read(HOST_SCRIPT)?.as_deref());
        Ok(match package {
            PackageType::Widget => Self::widget(ANY_OPTIONS.into(), halves, folder),
            PackageType::Effect if folder.join(EFFECT_SOURCE).is_file() => Self::shader_effect(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves),
            PackageType::Effect => Self::effect(ANY_OPTIONS.into(), halves, folder),
            PackageType::Background => Self::canvas(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves),
        })
    }

    pub fn with_halves(self, halves: HalfTypes) -> Self {
        Self { halves, ..self }
    }

    /// With the widget's `assets/` as they are now.
    pub fn with_resources(self, folder: &Path) -> Self {
        match self.keyboard {
            Keyboard::Widget | Keyboard::Effect => Self { resources: widget_resources(folder).0, ..self },
            Keyboard::Canvas { .. } | Keyboard::ShaderEffect { .. } => self,
        }
    }

    /// In the order they have to load, as later ones use types from earlier ones.
    pub fn definitions(&self, script: Script) -> Vec<LuauFile<'_>> {
        let file = |name, text| LuauFile { name, text };
        let standard = file("standard.d.luau", &STANDARD);
        let options = file("options.d.luau", self.options.as_str());
        let color = file("color.d.luau", definitions::COLOR);
        let shared = file("shared.d.luau", definitions::SHARED);
        let every_keyboard = [
            standard,
            color,
            shared,
            options,
            file("forwarded-options.d.luau", self.halves.forwarded_options),
            file("keyboard-bridge.d.luau", &self.halves.keyboard_messages),
            file("common.d.luau", definitions::COMMON),
            file("keyboard.d.luau", definitions::KEYBOARD),
        ];
        let keys = file("keys.d.luau", definitions::KEYS);
        match (script, &self.keyboard) {
            (Script::Keyboard, Keyboard::Widget) => [&every_keyboard[..], &[
                file("resources.d.luau", &self.resources),
                file("drawing.d.luau", definitions::DRAWING),
                file("widget.d.luau", definitions::WIDGET),
            ]]
            .concat(),
            (Script::Keyboard, Keyboard::Effect) => [&every_keyboard[..], &[
                keys,
                file("resources.d.luau", &self.resources),
                file("drawing.d.luau", definitions::DRAWING),
                file("script-effect.d.luau", definitions::SCRIPT_EFFECT),
            ]]
            .concat(),
            (Script::Keyboard, Keyboard::Canvas { inputs }) => [&every_keyboard[..], &[
                keys,
                file("shader-script.d.luau", definitions::SHADER_SCRIPT),
                file("canvas.d.luau", definitions::CANVAS),
                file("inputs.d.luau", inputs),
            ]]
            .concat(),
            (Script::Keyboard, Keyboard::ShaderEffect { inputs }) => [&every_keyboard[..], &[
                keys,
                file("shader-script.d.luau", definitions::SHADER_SCRIPT),
                file("shader-effect.d.luau", definitions::SHADER_EFFECT),
                file("inputs.d.luau", inputs),
            ]]
            .concat(),
            (Script::Host, _) => vec![
                standard,
                color,
                shared,
                options,
                file("host-bridge.d.luau", &self.halves.host_messages),
                file("common.d.luau", definitions::COMMON),
                file("resources.d.luau", &self.resources),
                file("host.d.luau", definitions::HOST),
            ],
            (Script::Options, _) => vec![
                file("standard.d.luau", &REPEATABLE),
                color,
                file("options-api.d.luau", definitions::OPTIONS_API),
                options,
                file("current.d.luau", definitions::CURRENT),
            ],
            (Script::Bridge, _) => vec![file("bridge-api.d.luau", glassdeck_messages::wrapper_definitions())],
        }
    }
}

/// What keeps a half's `script.resources` from being typed, such as two files with one key.
pub fn resource_problems(folder: &Path) -> Vec<String> {
    widget_resources(folder).1
}

/// The types for the folder's `assets/`, and the problems that kept a half's tree empty.
fn widget_resources(folder: &Path) -> (String, Vec<String>) {
    let mut problems = Vec::new();
    let resources = folder_resources(folder).unwrap_or_else(|e| {
        problems.push(format!("assets: {e:#}"));
        Vec::new()
    });
    let mut tree = |kind: ResourceKind| {
        ResourceTree::of(resources.iter().filter(|r| r.kind == kind).map(|r| &r.name)).unwrap_or_else(|e| {
            problems.push(format!("assets/{}: {e:#}", kind.folder()));
            ResourceTree::default()
        })
    };
    let (keyboard, host) = (tree(ResourceKind::Keyboard), tree(ResourceKind::Host));
    let note = |resource: &glassdeck_package::Resource| match glassdeck_package::SpriteFile::of(resource.name.as_str()) {
        Some(glassdeck_package::SpriteFile::Sheet { .. }) => glassdeck_package::sprite_note(folder, resource).ok(),
        _ => None,
    };
    (resource_definitions(&keyboard, &host, &note), problems)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const SCRIPTS: [Script; 4] = [Script::Keyboard, Script::Host, Script::Options, Script::Bridge];

    #[test]
    fn the_docs_know_which_type_files_each_script_gets() {
        use glassdeck_docs::Script as Documented;
        const MADE_FOR_EACH_PACKAGE: [&str; 7] =
            ["standard.d.luau", "options.d.luau", "keyboard-bridge.d.luau", "host-bridge.d.luau", "resources.d.luau", "inputs.d.luau", "current.d.luau"];
        for documented in Documented::ALL {
            let untyped = |package| ScriptTypes::untyped(package, Path::new("no-such-folder")).unwrap();
            let (types, script) = match documented {
                Documented::Widget => (untyped(PackageType::Widget), Script::Keyboard),
                Documented::Effect => (untyped(PackageType::Effect), Script::Keyboard),
                Documented::ShaderEffect => (ScriptTypes::shader_effect(ANY_INPUTS.into(), ANY_OPTIONS.into(), HalfTypes::of(None, None, None)), Script::Keyboard),
                Documented::Canvas => (untyped(PackageType::Background), Script::Keyboard),
                Documented::Host => (untyped(PackageType::Widget), Script::Host),
                Documented::Options => (untyped(PackageType::Widget), Script::Options),
                Documented::Bridge => (untyped(PackageType::Widget), Script::Bridge),
            };
            let loaded: Vec<&str> = types.definitions(script).iter().map(|file| file.name).filter(|name| !MADE_FOR_EACH_PACKAGE.contains(name)).collect();
            assert_eq!(loaded, documented.files(), "{documented:?}: change Script::files in glassdeck-docs to match");
        }
    }

    #[test]
    fn an_effect_with_a_shader_gets_the_shader_script_api_before_it_compiles() {
        let folder = std::env::temp_dir().join(format!("glassdeck-untyped-effect-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let names = |folder: &Path| ScriptTypes::untyped(PackageType::Effect, folder).unwrap().definitions(Script::Keyboard).iter().map(|f| f.name.to_owned()).collect::<Vec<_>>();
        assert!(names(&folder).contains(&"script-effect.d.luau".to_owned()));
        fs::write(folder.join(EFFECT_SOURCE), "").unwrap();
        assert!(names(&folder).contains(&"shader-effect.d.luau".to_owned()));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_widgets_files_are_typed_and_a_canvas_has_none() {
        let folder = std::env::temp_dir().join(format!("glassdeck-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard/icons")).unwrap();
        let widget = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        fs::write(folder.join("assets/keyboard/icons/partly-cloudy.svg"), "<svg/>").unwrap();
        let text = |types: &ScriptTypes| types.definitions(Script::Keyboard).iter().map(|f| f.text).collect::<String>();
        assert!(!text(&widget).contains("partly_cloudy"));
        assert!(text(&widget.with_resources(&folder)).contains("partly_cloudy: Resource"));

        let canvas = ScriptTypes::untyped(PackageType::Background, &folder).unwrap();
        assert_eq!(canvas.clone().with_resources(&folder), canvas);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn each_kind_of_keyboard_script_has_its_parts_and_nothing_else() {
        const ALL: &[&str] = &["widget", "script effect", "shader effect", "canvas"];
        const WITH_KEYS: &[&str] = &["script effect", "shader effect", "canvas"];
        const DRAWN: &[&str] = &["widget", "script effect"];
        const SHADED: &[&str] = &["shader effect", "canvas"];
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let halves = HalfTypes::of(None, None, None);
        let folder = Path::new("no-such-folder");
        let kinds = [
            ("widget", ScriptTypes::widget(ANY_OPTIONS.into(), halves.clone(), folder)),
            ("script effect", ScriptTypes::effect(ANY_OPTIONS.into(), halves.clone(), folder)),
            ("shader effect", ScriptTypes::shader_effect(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves.clone())),
            ("canvas", ScriptTypes::canvas(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves)),
        ];
        let table: &[(&str, &[&str])] = &[
            ("script.every(1, function() end)", ALL),
            ("print(system.cpu())", ALL),
            ("print(drift(1, vector.zero, vector.one, vector.one))", ALL),
            ("bridge.on_nothing = nil", &[]),
            ("print(script.keys[1].center)", WITH_KEYS),
            ("script.on_key(function(key, down) print(key.index, down) end)", WITH_KEYS),
            ("print(host.bridge)", &["widget"]),
            ("print(live.resource('photo'))", &["widget"]),
            ("script.on_draw(function(ui) end)", &["widget"]),
            ("script.redraw()", &["widget"]),
            ("script.on_draw_press(function(ui, press) print(press.age) end)", &["script effect"]),
            ("print(script.resources)", DRAWN),
            ("print(path.svg('M0 0 L1 1'))", DRAWN),
            ("script.on_frame(function(frame) print(frame.time) end)", SHADED),
            ("print(inputs)", SHADED),
        ];
        for (line, allowed) in table {
            let text = format!("--!strict
{line}
");
            for (kind, types) in &kinds {
                let problems = luau.check(&types.definitions(Script::Keyboard), LuauFile { name: "keyboard.luau", text: &text }).unwrap();
                assert_eq!(problems.is_empty(), allowed.contains(kind), "{kind}: {line}: {problems:?}");
            }
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn the_keyboard_half_only_has_on_options_if_theyre_forwarded() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let (options, host) = (Some("option('speed', field.range(1, 0, 2))"), Some("print('host')"));
        let typed = "export type Options = { speed: number }\nexport type Changed = { speed: boolean }\n";
        let folder = Path::new("no-such-folder");
        let problems = |halves: HalfTypes, line: &str| {
            let widget = ScriptTypes::widget(typed.into(), halves.clone(), folder);
            let canvas = ScriptTypes::canvas(ANY_INPUTS.into(), typed.into(), halves);
            let text = format!("--!strict\n{line}\n");
            [widget, canvas].map(|types| luau.check(&types.definitions(Script::Keyboard), LuauFile { name: "keyboard.luau", text: &text }).unwrap().len())
        };
        let right = "script.on_options(function(options) local speed: number = options.speed end)";
        assert_eq!(problems(HalfTypes::of(None, options, None), right), [0, 0]);
        for halves in [HalfTypes::of(None, None, None), HalfTypes::of(None, options, host), HalfTypes::of(None, None, host)] {
            assert!(problems(halves, right).iter().all(|&count| count > 0));
        }
        for wrong in ["script.on_options(function(options) print(options.sped) end)", "script.on_option(function() end)"] {
            assert!(problems(HalfTypes::of(None, options, None), wrong).iter().all(|&count| count > 0), "{wrong}");
        }
        assert_eq!(problems(HalfTypes::of(None, options, None), "script.on_draw(function(ui) ui:text('hi') end)")[0], 0);
        assert_eq!(problems(HalfTypes::of(None, None, host), "script.on_frame(function(frame) local t: number = frame.time end)")[1], 0);
        assert!(problems(HalfTypes::of(None, options, None), "script.on_draw(function(ui) ui:nothing() end)")[0] > 0);
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn sprites_are_typed() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-sprite-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
        fs::write(folder.join("assets/keyboard/flame.sprite.json"), r#"{ "cell": { "w": 8, "h": 8 } }"#).unwrap();
        fs::write(folder.join("assets/keyboard/flame.sprite.1.png"), "png").unwrap();
        fs::write(folder.join("assets/keyboard/dot.png"), "png").unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let made = "local flame = sprite.auto(script.resources.flame)
local walk = sprite.manual(script.resources.flame)
";
        let problems = |line: &str| {
            let text = format!("--!strict
{made}{line}
");
            luau.check(&types.definitions(Script::Keyboard), LuauFile { name: "keyboard.luau", text: &text }).unwrap()
        };
        let right = [
            "local count: number, seconds: number = flame.frames, flame.duration",
            "local n: number, d: number = flame:frame(1.5), walk:delay(2)",
            "flame:reset() flame:reset(0.5)",
            "script.on_draw(function(ui) ui:sprite(flame, { time = 1.5, offset = ui.size / 2, pivot = 0.5, size = 16, radius = 2 }) end)",
            "script.on_draw(function(ui) ui:sprite(walk, { frame = 2, size = vector.create(16, 8) }) end)",
            "script.on_draw(function(ui) ui:row({}, function() ui:sprite(walk) end) end)",
            "script.on_draw(function(ui) ui:rect({ offset = ui.size, pivot = vector.create(1, 1), size = 10, fill = color.hex('#ffffff'), shadow = { offset = vector.one } }) end)",
            "script.on_draw(function(ui) ui:text('hi', { offset = ui.size / 2, pivot = 0.5, font_size = 12 }) ui:text('hi', { size = ui.size, font_size = 'fill' }) end)",
            "script.on_draw(function(ui) ui:row({ size = 'fit', offset = ui.size, pivot = 1 }, function() ui:text('hi', { position = 'absolute', left = 2, top = 2 }) end) end)",
            "script.on_draw(function(ui) ui:arc(ui.size / 2, 10, 0, 90) end)",
            "local p = path.polygon({ vector.zero, vector.one, vector.create(2, 0) }):move(vector.zero):quad(vector.one, vector.zero):arc(vector.one, 2, 0, 90)",
            "local p = path.rect(vector.zero, vector.create(4, 2), 1) local c = path.circle(vector.one, 3)",
            "script.on_resize(function(size) local w: number = size.x end)",
        ];
        for line in right {
            assert_eq!(problems(line), [""; 0], "{line}");
        }
        let wrong = [
            "local s = sprite.auto(script.resources.dot)",
            "local s = sprite.auto(script.resources.flame, { cell = { w = 8, h = 8 } })",
            "script.on_draw(function(ui) ui:sprite(script.resources.flame) end)",
            "script.on_draw(function(ui) ui:sprite(walk, { frame = 'two' }) end)",
            "script.on_draw(function(ui) ui:sprite(flame, { time = 'now' }) end)",
            "script.on_draw(function(ui) ui:image(script.resources.flame) end)",
            "script.on_draw(function(ui) ui:sprite(walk, { frame = 2, offset = 3 }) end)",
            "script.on_draw(function(ui) ui:rect(0, 0, 1, 1) end)",
            "script.on_draw(function(ui) ui:text('hi', { font_size = 'big' }) end)",
            "script.on_draw(function(ui) ui:arc(1, 2, 10, 0, 90) end)",
            "local p = path.new():move(1, 2)",
            "local w: number = 0 script.on_draw(function(ui) w = ui.width end)",
            "local name: string = flame.frames",
            "local p = script.resources.flame_sprite_1",
        ];
        for line in wrong {
            assert!(!problems(line).is_empty(), "{line}");
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn scripts_are_typed_with_the_luau_they_get() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, Path::new("no-such-folder")).unwrap();
        let problems = |script: Script, line: &str| {
            let text = format!("--!strict\n{line}\n");
            luau.check(&types.definitions(script), LuauFile { name: "script.luau", text: &text }).unwrap()
        };
        let wrong = [
            "coroutine.wrap(print)",
            "local t = setmetatable({}, {})",
            "buffer.create(4)",
            "print(debug.traceback())",
            "require('./x')",
            "loadstring('')",
            "print(string.pack('b', 1))",
            "table.foreach({}, print)",
            "print(os.difftime(1, 2))",
            // Luau's own special checks
            "print(string.format('%d', 'x'))",
            "local a: string, b: string, c: string = string.match('a1', '(a)(%d)')",
            "print(table.clone({ a = 1 }).b)",
            "local list: { number } = {} table.insert(list, 'x')",
        ];
        let right = [
            "local list: { number } = { 2, 1 } table.sort(list) table.clear(list) print(#list, table.concat({ 'a' }, ','))",
            "local n: number = math.clamp(bit32.band(3, 1), 0, 1) + vector.magnitude(vector.one) print(n, utf8.len('a'))",
            "local parts: { string } = ('a,b'):split(',') print(parts, string.find('ab', 'b', 1, true))",
            "for key, value in pairs({ a = 1 }) do print(key, value, pcall(tostring, value)) end",
        ];
        for script in [Script::Keyboard, Script::Host, Script::Options] {
            for line in wrong {
                assert!(!problems(script, line).is_empty(), "{script:?}: {line}");
            }
            for line in right {
                assert_eq!(problems(script, line), [""; 0], "{script:?}: {line}");
            }
        }
        for line in ["print(os.time())", "print(math.random())"] {
            assert_eq!(problems(Script::Host, line), [""; 0], "{line}");
            assert!(!problems(Script::Options, line).is_empty(), "{line}");
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn untyped_definitions_load_and_allow_anything() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-untyped-{}", std::process::id()));
        for package in [PackageType::Widget, PackageType::Effect, PackageType::Background] {
            let types = ScriptTypes::untyped(package, &folder).unwrap();
            for script in SCRIPTS {
                let text = match (script, package) {
                    (Script::Keyboard, PackageType::Background) => "--!strict\ninputs.speed = 2\n",
                    (Script::Host, _) => "--!strict\nscript.on_options(function(options, changed) print(options.city.name, changed.city) end)\n",
                    (Script::Options, _) => "--!strict\nprint(current.city.name)\n",
                    _ => "--!strict\n",
                };
                let problems = luau.check(&types.definitions(script), LuauFile { name: "script.luau", text }).unwrap();
                assert!(problems.is_empty(), "{package:?} {script:?}: {problems:?}");
            }
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn an_effect_draws_presses_with_the_widget_ui() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-effect-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
        fs::write(folder.join("assets/keyboard/sparkle.sprite.json"), r#"{ "cell": { "w": 96, "h": 96 } }"#).unwrap();
        fs::write(folder.join("assets/keyboard/sparkle.sprite.1.png"), "png").unwrap();
        let types = ScriptTypes::untyped(PackageType::Effect, &folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let script = r##"--!strict
local burst = sprite.auto(script.resources.sparkle)
script.on_draw_press(function(ui: Ui, press: Press)
    if press.age >= burst.duration or (press.released and press.released > 1) then
        press.done()
        return
    end
    local key = press.key
    ui:sprite(burst, { time = press.age, offset = key.center, pivot = 0.5, size = key.size * 3 })
    local neighbour = script.keys[key.index + 1]
    ui:rect({ offset = neighbour.center - press.area.offset, pivot = 0.5, size = neighbour.size, radius = neighbour.radius, fill = color.hex("#ffffff40") })
end)
"##;
        let problems = luau.check(&types.definitions(Script::Keyboard), LuauFile { name: "keyboard.luau", text: script }).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let widget_only = "--!strict\nscript.on_draw(function(ui: Ui) end)\n";
        let problems = luau.check(&types.definitions(Script::Keyboard), LuauFile { name: "keyboard.luau", text: widget_only }).unwrap();
        assert!(!problems.is_empty(), "an effect has no script.on_draw");
    }
}
