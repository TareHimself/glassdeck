//! Luau's type checker, through `glassdeck_luau_check`, the small C++ wrapper over Luau's Analysis
//! library in `native/glassdeck-luau-check-native` that silo builds.

use std::ffi::{CString, c_char};
use std::path::Path;

use anyhow::{Context, Result, bail};

/// A Luau file as text: a definition file, or the script to check.
#[derive(Clone, Copy)]
pub struct LuauFile<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

#[repr(C)]
struct GdLuauFile {
    name: *const c_char,
    text: *const c_char,
}

#[repr(C)]
struct GdLuauText {
    _private: [u8; 0],
}

type Check = unsafe extern "C" fn(*const GdLuauFile, i32, *const GdLuauFile, *mut *mut GdLuauText) -> i32;
type TextData = unsafe extern "C" fn(*const GdLuauText) -> *const u8;
type TextSize = unsafe extern "C" fn(*const GdLuauText) -> usize;
type TextFree = unsafe extern "C" fn(*mut GdLuauText);

/// Mirrors `GdLuauStatus` in the wrapper's header.
const OK: i32 = 0;
const DEFINITIONS_FAILED: i32 = 2;

pub struct LuauChecker {
    check: Check,
    text_data: TextData,
    text_size: TextSize,
    text_free: TextFree,
    _library: libloading::Library,
}

impl LuauChecker {
    /// Loads `glassdeck_luau_check` from `dir`.
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(libloading::library_filename("glassdeck_luau_check"));
        // SAFETY: loading the wrapper runs no initialisers beyond the C++ runtime's.
        let library = unsafe { libloading::Library::new(&path) }.with_context(|| format!("loading {}", path.display()))?;
        // SAFETY: the symbols are the wrapper's exports, declared with these signatures in its header.
        unsafe {
            Ok(Self {
                check: *library.get(b"gd_luau_check\0")?,
                text_data: *library.get(b"gd_luau_text_data\0")?,
                text_size: *library.get(b"gd_luau_text_size\0")?,
                text_free: *library.get(b"gd_luau_text_free\0")?,
                _library: library,
            })
        }
    }

    /// Type-checks `script` in strict mode against `definitions`; each problem is "name:line:column: message".
    pub fn check(&self, definitions: &[LuauFile], script: LuauFile) -> Result<Vec<String>> {
        let strings = definitions
            .iter()
            .chain([&script])
            .map(|f| Ok((CString::new(f.name)?, CString::new(f.text).with_context(|| format!("{} has a NUL in it", f.name))?)))
            .collect::<Result<Vec<_>>>()?;
        let files: Vec<GdLuauFile> = strings.iter().map(|(name, text)| GdLuauFile { name: name.as_ptr(), text: text.as_ptr() }).collect();
        let (script, definitions) = files.split_last().expect("the script is always there");
        let count = i32::try_from(definitions.len()).context("too many definition files")?;
        let mut text = std::ptr::null_mut();
        // SAFETY: `strings` keeps every pointer alive for the call; the text is ours to free.
        let status = unsafe { (self.check)(definitions.as_ptr(), count, script, &mut text) };
        let text = self.take(text);
        match status {
            OK => Ok(text.lines().map(with_short_lists).collect()),
            DEFINITIONS_FAILED => bail!("Luau's type definitions didn't load:\n{}", text.trim_end()),
            other => bail!("the Luau checker failed with status {other}"),
        }
    }

    fn take(&self, text: *mut GdLuauText) -> String {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: `text` came from the wrapper and is freed exactly once, here.
        unsafe {
            let bytes = std::slice::from_raw_parts((self.text_data)(text), (self.text_size)(text));
            let owned = String::from_utf8_lossy(bytes).into_owned();
            (self.text_free)(text);
            owned
        }
    }
}

const TEXTS_SHOWN: usize = 5;

/// `problem` with each long list of texts, such as every key's id, cut to its first few. The editor's
/// `withShortLists` does the same.
fn with_short_lists(problem: &str) -> String {
    let between = "\" | \"";
    let mut parts = problem.split(between);
    let mut short = parts.next().unwrap_or_default().to_owned();
    let mut texts = 1;
    for part in parts {
        texts += 1;
        let end = part.find(['"', '\'']);
        if texts <= TEXTS_SHOWN {
            short.extend([between, part]);
        } else if let Some(end) = end {
            let after = part[end..].trim_start_matches('"');
            short.push_str("\" | ...");
            short.push_str(after.split_once("*TRUNCATED*").map_or(after, |(_, after)| after));
        }
        if end.is_some() {
            texts = 1;
        }
    }
    short
}

/// The canvas and widget script APIs, as the type checker reads them.
pub mod definitions {
    /// `Color` and the `color` helpers, which every script but bridge.luau gets
    pub const COLOR: &str = include_str!("../../glassdeck-luau/types/color.d.luau");
    /// `format` and `ease`, which every script gets
    pub const SHARED: &str = include_str!("../../glassdeck-luau/types/shared.d.luau");
    pub const COMMON: &str = include_str!("../../glassdeck-luau/types/common.d.luau");
    pub const HOST: &str = include_str!("../../glassdeck-luau/types/host.d.luau");
    pub const HOST_LIVE: &str = include_str!("../../glassdeck-luau/types/host-live.d.luau");
    pub const KEYBOARD_OPTIONS: &str = include_str!("../../glassdeck-luau/types/keyboard-options.d.luau");
    pub const OPTIONS_API: &str = include_str!("../../glassdeck-luau/types/options-api.d.luau");
    /// `Frame`, which a canvas's and a shader key effect's `keyboard.luau` share
    pub const SHADER_SCRIPT: &str = include_str!("../../glassdeck-luau/types/shader-script.d.luau");
    pub const CANVAS: &str = include_str!("../../glassdeck-luau/types/canvas.d.luau");
    pub const SHADER_EFFECT: &str = include_str!("../../glassdeck-luau/types/shader-effect.d.luau");
    /// The `ui`, paths and sprites a widget's or key effect's `keyboard.luau` draws with. Its options' fields
    /// are `read`, or Luau refuses a table made before the call, as `ui:row(card, ...)`, because the call
    /// could put another kind of value in it.
    pub const DRAWING: &str = include_str!("../../glassdeck-luau/types/drawing.d.luau");
    /// What every `keyboard.luau` gets
    pub const KEYBOARD: &str = include_str!("../../glassdeck-luau/types/keyboard.d.luau");
    /// The keys, which key effects and backgrounds add
    pub const KEYS: &str = include_str!("../../glassdeck-luau/types/keys.d.luau");
    /// `keyboard`, for every `keyboard.luau` but a key set's
    pub const KEY_NAMES: &str = include_str!("../../glassdeck-luau/types/key-names.d.luau");
    /// A widget's `keyboard.luau`: its `script` table and the host half's messages
    pub const WIDGET: &str = include_str!("../../glassdeck-luau/types/widget.d.luau");
    /// A key set's or layer's `keyboard.luau`: `Key`, its `keyboard`, and its `script` before its actions
    pub const KEY_SET: &str = include_str!("../../glassdeck-luau/types/key-set.d.luau");
    /// A key set's or layer's `config.luau`: `action`
    pub const KEY_SET_CONFIG: &str = include_str!("../../glassdeck-luau/types/key-set-config.d.luau");
    /// A key set's `config.luau` reads the set's values or an action's in `current`, so it isn't typed
    pub const ANY_CURRENT: &str = "declare current: any\n";
    /// The names key sets had before actions, typed so that using one says what to write instead
    pub const OLD_KEY_SET: &str = "declare extern type ScriptKeysIsNowScriptActions with\nend\n\n\
        declare extern type OldKeySet extends KeySet with\n    \
        keys: ScriptKeysIsNowScriptActions\n    \
        send: \"script.send is now keyboard.send\"\n    \
        hold: \"script.hold is now keyboard.hold\"\n    \
        release: \"script.release is now keyboard.release\"\nend\n";
    pub const OLD_KEY_SET_CONFIG: &str = "declare key: \"key(...) is now action(...)\"\n";
    /// A controller's `keyboard.luau`: `layers.controlled`
    pub const CONTROLLER: &str = include_str!("../../glassdeck-luau/types/controller.d.luau");
    /// A layer's `keyboard.luau`: its sub-layers' types, and its `script` before its actions
    pub const LAYER: &str = include_str!("../../glassdeck-luau/types/layer.d.luau");
    /// A script key effect's `keyboard.luau`: its `script` table and `Press`
    pub const SCRIPT_EFFECT: &str = include_str!("../../glassdeck-luau/types/script-effect.d.luau");
    /// `config.luau`'s `current`, typed by the options' own types without their secrets
    pub const CURRENT: &str = "declare current: Current\n";
    /// The message kinds `bridge.luau` writes its messages with
    pub const BRIDGE_API: &str = include_str!("../../glassdeck-luau/types/bridge-api.d.luau");

    /// A type file as luau-lsp and the docs take it, which can't read `read` fields.
    pub fn without_read(text: &str) -> String {
        text.split_inclusive('\n').map(|line| if line.trim_start().starts_with("--") { line.to_owned() } else { line.replace("read ", "") }).collect()
    }

    /// Each script's API: the kinds of `keyboard.luau`, then of `host.luau`, `config.luau` and `bridge.luau`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum ScriptApi {
        Widget,
        KeySet,
        Layer,
        Controller,
        ScriptEffect,
        ShaderEffect,
        Canvas,
        Host,
        LayerHost,
        Options,
        KeySetOptions,
        Bridge,
    }

    /// A type file a script loads, by the name the checker's problems give.
    #[derive(Clone, Copy, Debug)]
    pub struct TypeFile {
        pub name: &'static str,
        pub source: TypeSource,
    }

    #[derive(Clone, Copy, Debug)]
    pub enum TypeSource {
        /// One of the API's files in glassdeck-luau's `types` folder, which the docs document
        Api(&'static str),
        /// KEYBOARD_OPTIONS for a package with options, else an `OptionsEvent` without them
        KeyboardOptions,
        /// Text of its own, which the docs leave out
        Plain(&'static str),
        /// Made by the caller, for each package or from glassdeck-luau's standard library lists
        Made(Made),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Made {
        Standard,
        /// The standard library without what can answer differently each time
        RepeatableStandard,
        Options,
        KeyboardBridge,
        HostBridge,
        Resources,
        Inputs,
        /// Every key's id
        KeyIds,
        /// A key set's or layer's actions, typed from its `config.luau`, and `script` with them
        KeySetActions,
        /// A layer's sub-layers by name, as `sublayers`
        SubLayers,
    }

    const fn api(name: &'static str, text: &'static str) -> TypeFile {
        TypeFile { name, source: TypeSource::Api(text) }
    }

    const fn made(name: &'static str, made: Made) -> TypeFile {
        TypeFile { name, source: TypeSource::Made(made) }
    }

    const EVERY_KEYBOARD: [TypeFile; 9] = [
        made("standard.d.luau", Made::Standard),
        api("color.d.luau", COLOR),
        api("shared.d.luau", SHARED),
        made("options.d.luau", Made::Options),
        TypeFile { name: "keyboard-options.d.luau", source: TypeSource::KeyboardOptions },
        made("keyboard-bridge.d.luau", Made::KeyboardBridge),
        api("common.d.luau", COMMON),
        api("keyboard.d.luau", KEYBOARD),
        made("key-ids.d.luau", Made::KeyIds),
    ];

    const EVERY_HOST: [TypeFile; 8] = [
        made("standard.d.luau", Made::Standard),
        api("color.d.luau", COLOR),
        api("shared.d.luau", SHARED),
        made("options.d.luau", Made::Options),
        made("host-bridge.d.luau", Made::HostBridge),
        api("common.d.luau", COMMON),
        made("resources.d.luau", Made::Resources),
        api("host.d.luau", HOST),
    ];

    impl ScriptApi {
        pub const ALL: [ScriptApi; 12] = [
            ScriptApi::Widget,
            ScriptApi::KeySet,
            ScriptApi::Layer,
            ScriptApi::Controller,
            ScriptApi::ScriptEffect,
            ScriptApi::ShaderEffect,
            ScriptApi::Canvas,
            ScriptApi::Host,
            ScriptApi::LayerHost,
            ScriptApi::Options,
            ScriptApi::KeySetOptions,
            ScriptApi::Bridge,
        ];

        /// In the order they have to load, as later ones use types from earlier ones.
        pub fn files(self) -> Vec<TypeFile> {
            let key_set = |own: &[TypeFile]| [&EVERY_KEYBOARD[..], own].concat();
            let keyboard = |own: &[TypeFile]| [&EVERY_KEYBOARD[..], &[api("key-names.d.luau", KEY_NAMES)], own].concat();
            let keys = api("keys.d.luau", KEYS);
            match self {
                ScriptApi::Widget => keyboard(&[made("resources.d.luau", Made::Resources), api("drawing.d.luau", DRAWING), api("widget.d.luau", WIDGET)]),
                ScriptApi::KeySet => key_set(&[
                    made("resources.d.luau", Made::Resources),
                    api("drawing.d.luau", DRAWING),
                    api("key-set.d.luau", KEY_SET),
                    TypeFile { name: "old-key-set.d.luau", source: TypeSource::Plain(OLD_KEY_SET) },
                    made("key-set-actions.d.luau", Made::KeySetActions),
                ]),
                ScriptApi::Layer => key_set(&[
                    made("resources.d.luau", Made::Resources),
                    api("drawing.d.luau", DRAWING),
                    api("key-set.d.luau", KEY_SET),
                    api("layer.d.luau", LAYER),
                    made("sub-layers.d.luau", Made::SubLayers),
                    made("layer-actions.d.luau", Made::KeySetActions),
                ]),
                ScriptApi::Controller => keyboard(&[made("resources.d.luau", Made::Resources), api("controller.d.luau", CONTROLLER)]),
                ScriptApi::ScriptEffect => keyboard(&[
                    keys,
                    made("resources.d.luau", Made::Resources),
                    api("drawing.d.luau", DRAWING),
                    api("script-effect.d.luau", SCRIPT_EFFECT),
                ]),
                ScriptApi::ShaderEffect => keyboard(&[
                    keys,
                    api("shader-script.d.luau", SHADER_SCRIPT),
                    api("shader-effect.d.luau", SHADER_EFFECT),
                    made("inputs.d.luau", Made::Inputs),
                ]),
                ScriptApi::Canvas => keyboard(&[keys, api("shader-script.d.luau", SHADER_SCRIPT), api("canvas.d.luau", CANVAS), made("inputs.d.luau", Made::Inputs)]),
                ScriptApi::Host => [&EVERY_HOST[..], &[api("host-live.d.luau", HOST_LIVE)]].concat(),
                ScriptApi::LayerHost => EVERY_HOST.to_vec(),
                ScriptApi::Options => vec![
                    made("standard.d.luau", Made::RepeatableStandard),
                    api("color.d.luau", COLOR),
                    api("options-api.d.luau", OPTIONS_API),
                    made("options.d.luau", Made::Options),
                    TypeFile { name: "current.d.luau", source: TypeSource::Plain(CURRENT) },
                ],
                ScriptApi::KeySetOptions => vec![
                    made("standard.d.luau", Made::RepeatableStandard),
                    api("color.d.luau", COLOR),
                    api("options-api.d.luau", OPTIONS_API),
                    api("key-set-config.d.luau", KEY_SET_CONFIG),
                    TypeFile { name: "old-key-set-config.d.luau", source: TypeSource::Plain(OLD_KEY_SET_CONFIG) },
                    TypeFile { name: "current.d.luau", source: TypeSource::Plain(ANY_CURRENT) },
                ],
                ScriptApi::Bridge => vec![api("bridge-api.d.luau", BRIDGE_API)],
            }
        }

        /// The files it gets from glassdeck-luau's `types` folder, which the docs document.
        pub fn documented(self) -> Vec<&'static str> {
            self.files()
                .into_iter()
                .filter(|file| matches!(file.source, TypeSource::Api(_) | TypeSource::KeyboardOptions))
                .map(|file| file.name)
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_of_texts_are_cut_short() {
        let list = |last: &str| format!("Expected this to be '\"A\" | \"B\" | \"C\" | \"D\" | \"E\" | \"F\" | \"G{last}', but got '\"X\"'");
        for last in ["\"", "\"... *TRUNCATED*", "... *TRUNCATED*", "\" | ... *TRUNCATED*"] {
            assert_eq!(with_short_lists(&list(last)), "Expected this to be '\"A\" | \"B\" | \"C\" | \"D\" | \"E\" | ...', but got '\"X\"'", "{last}");
        }
        for short in ["Expected this to be '\"A\" | \"B\"', but got 'number'", "Unknown global 'x'"] {
            assert_eq!(with_short_lists(short), short);
        }
    }
}
