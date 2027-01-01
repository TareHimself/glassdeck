//! Compiles canvases and shader effects for each GPU driver, keeps the code so it's only compiled again
//! when it has to be, and makes `.board`s with it.

use std::borrow::Borrow;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use glassdeck_proto::RunsOn;
use glassdeck_package::{
    ArmCode, Board, BoardCompiler, BoardPictures, OtherError, PackageError, PictureEncoder, CanvasCode, CanvasSource, Deck, EFFECT_SOURCE, EffectArmCode, EffectCode, EffectSource, MurrineCode, MurrineFunction,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::warning::Warning;
use crate::pack::{CANVAS_SOURCE, compile_arm, compile_effect_arm, compile_effect_murrine, compile_murrine};
use crate::shaderc::Shaderc;
use crate::{Slang, Source};

/// Compiles one kind of shader, canvases or effects, for one GPU driver.
pub trait ShaderCompiler {
    type Source: Shader;
    type Code: Serialize + DeserializeOwned;
    const NAME: &'static str;
    /// The fingerprint of what it makes from the sample shaders, which the compile cache keys on, so
    /// shaders are compiled again when Slang, our API or glue, what's done to Slang's output, the code's
    /// format, or for Murrine, glassdeck-shaderc or its options change. `code_fingerprints_are_recorded`
    /// says when it has to be recorded again.
    const CODE: u32;
    fn compile(&self, source: &Self::Source, warnings: &mut Vec<Warning>) -> Result<Self::Code>;
}

/// What decides a shader's code: its text, and whether a script writes its inputs.
pub trait Shader {
    fn text(&self) -> &str;
    fn scripted(&self) -> bool;
}

impl Shader for CanvasSource {
    fn text(&self) -> &str {
        &self.shader
    }
    fn scripted(&self) -> bool {
        self.scripted
    }
}

impl Shader for EffectSource {
    fn text(&self) -> &str {
        &self.shader
    }
    fn scripted(&self) -> bool {
        self.scripted
    }
}

/// GL shaders, which ARM's driver compiles on the keyboard
pub struct ArmCompiler<'a> {
    slang: &'a Slang,
}

impl ShaderCompiler for ArmCompiler<'_> {
    type Source = CanvasSource;
    type Code = ArmCode;
    const NAME: &'static str = "arm";
    const CODE: u32 = 0xc34e_a708;

    fn compile(&self, source: &CanvasSource, _warnings: &mut Vec<Warning>) -> Result<ArmCode> {
        compile_arm(self.slang, source, CANVAS_SOURCE)
    }
}

/// Code for the keyboard's GPU
pub struct MurrineCompiler<'a> {
    slang: &'a Slang,
    shaderc: &'a Shaderc,
}

impl ShaderCompiler for MurrineCompiler<'_> {
    type Source = CanvasSource;
    type Code = MurrineCode;
    const NAME: &'static str = "murrine";
    const CODE: u32 = glassdeck_package::MURRINE_CANVAS_CODE;

    fn compile(&self, source: &CanvasSource, warnings: &mut Vec<Warning>) -> Result<MurrineCode> {
        let shader = Source { name: "canvas", path: CANVAS_SOURCE, text: &source.shader };
        let functions = compile_murrine(self.slang, shader, source.scripted)?
            .iter()
            .map(|function| self.shaderc.compile(function, warnings).with_context(|| format!("compiling {} for the keyboard's GPU", function.name)))
            .collect::<Result<_>>()?;
        Ok(MurrineCode::new(functions))
    }
}

/// A shader effect's GLSL ES, which the app's preview draws
pub struct ArmEffectCompiler<'a> {
    slang: &'a Slang,
}

impl ShaderCompiler for ArmEffectCompiler<'_> {
    type Source = EffectSource;
    type Code = EffectArmCode;
    const NAME: &'static str = "arm-effect";
    const CODE: u32 = 0x81af_8f06;

    fn compile(&self, source: &EffectSource, _warnings: &mut Vec<Warning>) -> Result<EffectArmCode> {
        compile_effect_arm(self.slang, source, EFFECT_SOURCE)
    }
}

/// A shader effect's code for the keyboard's GPU, drawn once for each press
pub struct MurrineEffectCompiler<'a> {
    slang: &'a Slang,
    shaderc: &'a Shaderc,
}

impl ShaderCompiler for MurrineEffectCompiler<'_> {
    type Source = EffectSource;
    type Code = MurrineFunction;
    const NAME: &'static str = "murrine-effect";
    const CODE: u32 = glassdeck_package::MURRINE_EFFECT_CODE;

    fn compile(&self, source: &EffectSource, warnings: &mut Vec<Warning>) -> Result<MurrineFunction> {
        let shader = Source { name: "effect", path: EFFECT_SOURCE, text: &source.shader };
        let function = compile_effect_murrine(self.slang, shader, source.scripted)?;
        self.shaderc.compile(&function, warnings).with_context(|| format!("compiling {} for the keyboard's GPU", function.name))
    }
}

/// How much code is kept. The oldest goes first.
const MAX_SAVED: usize = 256;

/// Code that's already been compiled, in files named by compiler, code version and source.
struct SavedCode {
    folder: PathBuf,
}

impl SavedCode {
    /// The code `compiler` made for `source`, compiled now if it isn't saved.
    fn get<C: ShaderCompiler>(&self, compiler: &C, source: &C::Source, warnings: &mut Vec<Warning>) -> Result<C::Code> {
        let path = self.folder.join(format!("{}-{:08x}-{}.json", C::NAME, C::CODE, source_hash(source)));
        match read_saved(&path) {
            Ok(Some(code)) => return Ok(code),
            Ok(None) => {}
            Err(e) => warnings.push(Warning::SavedCodeUnusable(e)),
        }
        let code = compiler.compile(source, warnings)?;
        if let Err(e) = self.save(&path, &code) {
            warnings.push(Warning::CodeNotSaved(e));
        }
        Ok(code)
    }

    fn save(&self, path: &Path, code: &impl Serialize) -> Result<()> {
        fs::create_dir_all(&self.folder).with_context(|| format!("creating {}", self.folder.display()))?;
        let json = serde_json::to_string(code)?;
        let staging = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&staging, format!("{}\n{json}", hash(json.as_bytes()))).with_context(|| format!("writing {}", staging.display()))?;
        fs::rename(&staging, path).with_context(|| format!("moving {} into place", path.display()))?;
        self.drop_oldest()
    }

    fn drop_oldest(&self) -> Result<()> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.folder).with_context(|| format!("reading {}", self.folder.display()))? {
            let entry = entry?;
            files.push((entry.metadata()?.modified()?, entry.path()));
        }
        files.sort();
        for (_, old) in &files[..files.len().saturating_sub(MAX_SAVED)] {
            fs::remove_file(old).with_context(|| format!("removing {}", old.display()))?;
        }
        Ok(())
    }
}

/// `None` if there's none. Its hash is checked, as damaged code could hang the GPU.
fn read_saved<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let (expected, json) = text.split_once('\n').unwrap_or_default();
    ensure!(expected == hash(json.as_bytes()), "{} is damaged", path.display());
    serde_json::from_str(json).map(Some).with_context(|| format!("parsing {}", path.display()))
}

fn source_hash(source: &impl Shader) -> String {
    let scripted: &[u8] = if source.scripted() { b"scripted\n" } else { b"unscripted\n" };
    hash(&[scripted, source.text().as_bytes()].concat())
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Both compilers, and the code they've made. The app and CLI share it.
pub struct Compilers {
    pub slang: Slang,
    shaderc: Shaderc,
    saved: SavedCode,
}

impl Compilers {
    /// `native`: the folder Slang and glassdeck-shaderc are in.
    pub fn load(native: &Path) -> Result<Self> {
        let folder = glassdeck_paths::DataFolder::find()?.cache().join("code");
        Ok(Self { slang: Slang::load(native)?, shaderc: Shaderc::in_folder(native), saved: SavedCode { folder } })
    }

    pub fn arm(&self, source: &CanvasSource, warnings: &mut Vec<Warning>) -> Result<ArmCode> {
        self.saved.get(&ArmCompiler { slang: &self.slang }, source, warnings)
    }

    fn murrine(&self, source: &CanvasSource, warnings: &mut Vec<Warning>) -> Result<MurrineCode> {
        self.saved.get(&MurrineCompiler { slang: &self.slang, shaderc: &self.shaderc }, source, warnings)
    }

    pub fn effect_arm(&self, source: &EffectSource, warnings: &mut Vec<Warning>) -> Result<EffectArmCode> {
        self.saved.get(&ArmEffectCompiler { slang: &self.slang }, source, warnings)
    }

    fn effect_murrine(&self, source: &EffectSource, warnings: &mut Vec<Warning>) -> Result<MurrineFunction> {
        self.saved.get(&MurrineEffectCompiler { slang: &self.slang, shaderc: &self.shaderc }, source, warnings)
    }

    /// A canvas's code for both drivers. A canvas the host draws goes without Murrine code when Murrine
    /// can't compile it, as the keyboard never draws it.
    fn canvas(&self, source: &CanvasSource, runs_on: RunsOn, warnings: &mut Vec<Warning>) -> Result<CanvasCode> {
        let arm = self.arm(source, warnings).context("compiling the canvas for ARM's driver")?;
        let murrine = match (self.murrine(source, warnings).context("compiling the canvas for Murrine"), runs_on) {
            (Ok(murrine), _) => Some(murrine),
            (Err(e), RunsOn::Keyboard) => return Err(e),
            (Err(e), RunsOn::Host) => {
                warnings.push(Warning::HostOnly(e));
                None
            }
        };
        Ok(CanvasCode { arm, murrine })
    }

    /// A shader effect's code for both drivers.
    fn effect(&self, source: &EffectSource, warnings: &mut Vec<Warning>) -> Result<EffectCode> {
        let arm = self.effect_arm(source, warnings).context("compiling the effect for GL")?;
        let murrine = self.effect_murrine(source, warnings).context("compiling the effect for Murrine")?;
        Ok(EffectCode { arm, murrine })
    }
}

/// Makes the keyboard's `.board` from a `.deck`. `compilers` are only loaded for a canvas or a shader
/// effect, which are compiled for both drivers. `runs_on` says who draws a canvas.
pub fn build_board(deck: &Deck, out: &Path, compilers: impl FnOnce() -> Result<Compilers>, pictures: &AstcPictures, runs_on: RunsOn, warnings: &mut Vec<Warning>) -> Result<Board, PackageError> {
    deck.write_board(out, LoadWhenNeeded::new(compilers, runs_on, warnings), BoardPictures::ForTheKeyboard(pictures))
}

/// A board's pictures as the keyboard's GPU reads them: an ASTC 4x4 `.astc` file, squeezed by zstd.
pub struct AstcPictures {
    encoder: glassdeck_astc::Encoder,
}

/// zstd's level for pictures: slow to squeeze, as quick as any to unpack
const PICTURE_ZSTD_LEVEL: i32 = 19;

impl AstcPictures {
    /// `native`: the folder glassdeck_astc is in.
    pub fn load(native: &Path) -> Result<Self> {
        Ok(Self { encoder: glassdeck_astc::Encoder::load(native)? })
    }
}

impl PictureEncoder for AstcPictures {
    fn encode(&self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, OtherError> {
        let image = self.encoder.encode(rgba, width, height, glassdeck_astc::Block::FOUR, glassdeck_astc::Quality::Medium)?;
        Ok(zstd::bulk::compress(&image.to_file(), PICTURE_ZSTD_LEVEL)?)
    }
}

/// Compilers that `load` loads only if the deck has code to compile, for a canvas drawn where `runs_on` says.
pub struct LoadWhenNeeded<'a, F> {
    load: F,
    runs_on: RunsOn,
    warnings: &'a mut Vec<Warning>,
}

impl<'a, F> LoadWhenNeeded<'a, F> {
    pub fn new<C: Borrow<Compilers>>(load: F, runs_on: RunsOn, warnings: &'a mut Vec<Warning>) -> Self
    where
        F: FnOnce() -> Result<C>,
    {
        Self { load, runs_on, warnings }
    }
}

impl<F: FnOnce() -> Result<C>, C: Borrow<Compilers>> BoardCompiler for LoadWhenNeeded<'_, F> {
    fn compile_canvas(self, source: &CanvasSource) -> Result<CanvasCode, OtherError> {
        Ok((self.load)()?.borrow().canvas(source, self.runs_on, self.warnings)?)
    }

    fn compile_effect(self, source: &EffectSource) -> Result<EffectCode, OtherError> {
        Ok((self.load)()?.borrow().effect(source, self.warnings)?)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use murrine::program::Program;

    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glassdeck-code-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn saved(&self) -> SavedCode {
            SavedCode { folder: self.0.clone() }
        }

        fn files(&self) -> Vec<PathBuf> {
            let mut files: Vec<_> = fs::read_dir(&self.0).unwrap().map(|entry| entry.unwrap().path()).collect();
            files.sort();
            files
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Counts how often it compiles. An empty shader fails.
    struct Counting<const VERSION: u32>(Cell<u32>);

    impl<const VERSION: u32> ShaderCompiler for Counting<VERSION> {
        type Source = CanvasSource;
        type Code = String;
        const NAME: &'static str = "counting";
        const CODE: u32 = VERSION;

        fn compile(&self, source: &CanvasSource, _warnings: &mut Vec<Warning>) -> Result<String> {
            self.0.set(self.0.get() + 1);
            ensure!(!source.shader.is_empty(), "there's no shader");
            Ok(format!("{VERSION}: {}", source.shader))
        }
    }

    fn source(shader: &str, scripted: bool) -> CanvasSource {
        CanvasSource { shader: shader.into(), scripted }
    }

    #[test]
    fn code_is_compiled_once_for_each_version_and_source() {
        let scratch = Scratch::new("once");
        let saved = scratch.saved();
        let first = Counting::<1>(Cell::new(0));
        for (n, (shader, scripted)) in [("a", false), ("a", true), ("b", false)].into_iter().enumerate() {
            for _ in 0..2 {
                assert_eq!(saved.get(&first, &source(shader, scripted), &mut Vec::new()).unwrap(), format!("1: {shader}"));
                assert_eq!(first.0.get(), n as u32 + 1);
            }
        }
        let second = Counting::<2>(Cell::new(0));
        assert_eq!(saved.get(&second, &source("a", false), &mut Vec::new()).unwrap(), "2: a");
        assert_eq!((first.0.get(), second.0.get()), (3, 1));
        assert_eq!(scratch.files().len(), 4);
    }

    #[test]
    fn damaged_code_is_compiled_again_and_replaced() {
        let scratch = Scratch::new("damaged");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        drop(saved.get(&compiler, &source("a", false), &mut Vec::new()).unwrap());
        let path = scratch.files().remove(0);
        let good = fs::read(&path).unwrap();
        let mut changed = good.clone();
        *changed.last_mut().unwrap() ^= 1;
        for (n, bad) in [changed, good[..good.len() / 2].to_vec(), Vec::new(), vec![0xFF; 8]].into_iter().enumerate() {
            fs::write(&path, bad).unwrap();
            let mut warnings = Vec::new();
            assert_eq!(saved.get(&compiler, &source("a", false), &mut warnings).unwrap(), "1: a");
            assert!(matches!(warnings[..], [Warning::SavedCodeUnusable(_)]), "{warnings:?}");
            assert_eq!(compiler.0.get(), n as u32 + 2);
            assert_eq!(fs::read(&path).unwrap(), good);
        }
    }

    #[test]
    fn damaged_code_is_a_warning_even_when_compiling_it_again_fails() {
        let scratch = Scratch::new("damaged-failed");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        drop(saved.get(&compiler, &source("a", false), &mut Vec::new()).unwrap());
        fs::rename(scratch.files().remove(0), scratch.0.join(format!("counting-00000001-{}.json", source_hash(&source("", false))))).unwrap();
        fs::write(scratch.files().remove(0), "damaged").unwrap();
        let mut warnings = Vec::new();
        assert!(saved.get(&compiler, &source("", false), &mut warnings).is_err());
        assert!(matches!(warnings[..], [Warning::SavedCodeUnusable(_)]), "{warnings:?}");
    }

    #[test]
    fn failures_arent_saved() {
        let scratch = Scratch::new("failed");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        assert!(saved.get(&compiler, &source("", false), &mut Vec::new()).is_err());
        assert!(saved.get(&compiler, &source("", false), &mut Vec::new()).is_err());
        assert_eq!(compiler.0.get(), 2);
        assert!(!scratch.0.exists());
    }

    #[test]
    fn only_so_much_code_is_kept() {
        let scratch = Scratch::new("oldest");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        for n in 0..MAX_SAVED + 3 {
            drop(saved.get(&compiler, &source(&n.to_string(), false), &mut Vec::new()).unwrap());
        }
        assert_eq!(scratch.files().len(), MAX_SAVED);
        let before = compiler.0.get();
        drop(saved.get(&compiler, &source(&(MAX_SAVED + 2).to_string(), false), &mut Vec::new()).unwrap());
        assert_eq!(compiler.0.get(), before, "the newest is kept");
    }

    /// Between them: passes, feedback, textures, loops, inputs, a pilot and the API's functions
    const CANVASES: [(&str, bool); 2] = [
        (
            "import glassdeck;
            [Inputs] struct Inputs { float level = 0.5; float3 tint = 1.0; float bars[8]; uint count = 3; }
            [Target] [Feedback] [Scale(0.25)] [FormatRGBA16F] Sampler2D<half4> trail;
            [Target] [Scale(0.5)] [FormatRGBA8] Sampler2D<float4> glow;
            [Pass(0)] [Writes(\"trail\")] half4 fade(Pixel p, Inputs i) {
                return half4(trail.Sample(p.uv).rgb * half(0.95) + half(i.level * random(int2(p.uv * 64.0))), 1.0h);
            }
            [Pass(1)] [Writes(\"glow\")] float4 spread(Pixel p, Inputs i) {
                float4 sum = 0.0;
                [loop] for (int n = -2; n <= 2; n++) sum += trail.Sample(p.uv + float2(n, 0) * 0.01);
                return sum / 5.0;
            }
            [Canvas] [Scale(0.5)] [FrameRate(30)] half4 draw(Pixel p, Inputs i) {
                float bar = i.bars[min(uint(p.uv.x * 8.0), 7u)] * float(i.count);
                return half4(half3(glow.Sample(p.uv).rgb * i.tint * bar), 1.0h);
            }",
            true,
        ),
        (
            "import glassdeck;
            [Canvas] float4 draw(Pixel p) {
                float t = frame.time;
                float k = sin(t * 3.0) + cos(t * 5.0) + sin(t * 7.0 + 1.0) + cos(t * 11.0 + 2.0) + sqrt(abs(t));
                float3 colour = 0.0;
                [unroll] for (int n = 0; n < 3; n++) colour[n] = sin(k + p.uv.x * float(n + 1)) / (1.0 + p.uv.y);
                return float4(colour + random3(int2(p.uv * 512.0)) * 0.01, 1.0);
            }",
            false,
        ),
    ];

    /// A ring from its inputs, and a glow from its initializers.
    const EFFECTS: [(&str, bool); 3] = [
        (
            "import glassdeck;
            [Inputs] struct Inputs { half3 colour; float speed; }
            [Effect] half4 ring(Press press, float2 local, Inputs i) {
                float r = press.age * i.speed;
                half edge = half(1.0 - smoothstep(0.0, 6.0, abs(length(local) - r)));
                half fade = half(saturate(1.0 - press.age / 0.6));
                return half4(i.colour * edge * fade, edge * fade);
            }",
            true,
        ),
        (
            "import glassdeck;
            [Inputs] struct Inputs { half3 colour = half3(0.9h, 0.5h, 1.0h); }
            [Effect] float4 glow(Press press, float2 local, Inputs i) {
                half held = press.released < 0.0 ? 1.0h : half(saturate(1.0 - press.released / 0.3));
                half light = bump(local, float2(0.0), max(press.key.size.x, press.key.size.y)) * held;
                return float4(float3(i.colour * light), float(light));
            }",
            false,
        ),
        (
            "import glassdeck;
            [Effect] half4 rings(Press press, float2 local) {
                half4 colour = half4(0.0h);
                for (int n = 0; n < 2; n++) {
                    float t = press.age - float(n) * 0.1;
                    if (t < 0.0) continue;
                    half edge = half(1.0 - smoothstep(0.0, 4.0, abs(length(local) - t * 60.0)));
                    colour += half4(edge, edge, edge, edge);
                }
                return colour;
            }",
            false,
        ),
    ];

    /// A hash's first 8 hex digits, as a fingerprint.
    fn fingerprint(bytes: &[u8]) -> u32 {
        u32::from_str_radix(&hash(bytes)[..8], 16).expect("a hash is hex")
    }

    /// `glassdeck.slang`'s fingerprint when the code fingerprints were last checked
    const SLANG_MODULE: u32 = 0xb954_b4a7;

    /// Changing it can change every canvas's code, and the built-in gradient's.
    #[test]
    fn the_slang_module_was_checked_since_it_last_changed() {
        let now = fingerprint(include_str!("../slang/glassdeck.slang").replace("\r\n", "\n").as_bytes());
        assert_eq!(SLANG_MODULE, now, "run cargo test -p glassdeck-slang -- --ignored, do what it says, then set SLANG_MODULE to {now:#010x}");
    }

    /// It can't tell what a change means, or see one that isn't in the text, so it only asks.
    #[test]
    fn the_api_fingerprint_is_recorded() {
        use glassdeck_luau::standard::Standard;
        use glassdeck_luau_check::definitions;
        let standard = [Standard::All, Standard::Repeatable].map(Standard::definitions);
        let key_ids = glassdeck_luau::keyboard::key_id_definitions();
        let api = [
            include_str!("../slang/glassdeck.slang"),
            &standard[0],
            &standard[1],
            definitions::COLOR,
            definitions::SHARED,
            definitions::COMMON,
            &definitions::without_read(definitions::DRAWING),
            definitions::KEYBOARD,
            definitions::KEYS,
            &key_ids,
            definitions::KEY_NAMES,
            definitions::KEY_SET,
            definitions::KEY_SET_CONFIG,
            definitions::LAYER,
            definitions::CONTROLLER,
            definitions::WIDGET,
            definitions::SCRIPT_EFFECT,
            definitions::SHADER_SCRIPT,
            definitions::CANVAS,
            definitions::SHADER_EFFECT,
            definitions::HOST,
            definitions::HOST_LIVE,
            definitions::KEYBOARD_OPTIONS,
            definitions::OPTIONS_API,
            definitions::CURRENT,
            definitions::BRIDGE_API,
        ];
        let now = fingerprint(api.join("\0").replace("\r\n", "\n").as_bytes());
        assert_eq!(
            glassdeck_package::API_FINGERPRINT,
            now,
            "the API changed: set API_FINGERPRINT in glassdeck-package to {now:#010x}. Change API itself only at a release, as its README says"
        );
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn the_built_in_gradient_is_up_to_date() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/canvases/gradient");
        let native = crate::test_native();
        let scratch = Scratch::new("gradient");
        let deck = glassdeck_package::pack_folder(&folder, &scratch.0.join("gradient.deck")).unwrap();
        let board = build_board(&deck, &scratch.0.join("gradient.board"), || Compilers::load(&native), &AstcPictures::load(&native).unwrap(), RunsOn::Keyboard, &mut Vec::new()).unwrap();
        let now = fs::read(board.path().unwrap()).unwrap();
        let before = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../glassdeck-gpu/builtin/gradient.board")).unwrap();
        assert!(now == before, "build it again: glassdeck board content/canvases/gradient --out crates/glassdeck-gpu/builtin/gradient.board");
    }

    fn check_code<C: ShaderCompiler>(compiler: &C, sources: &[C::Source]) {
        let codes: Vec<_> = sources.iter().map(|source| compiler.compile(source, &mut Vec::new()).unwrap()).collect();
        let now = fingerprint(&serde_json::to_vec(&codes).unwrap());
        assert_eq!(C::CODE, now, "{}'s code changed: set its CODE to {now:#010x}", C::NAME);
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn code_fingerprints_are_recorded() {
        let native = crate::test_native();
        let (slang, shaderc) = (Slang::load(&native).unwrap(), Shaderc::in_folder(&native));
        let canvases: Vec<_> = CANVASES.iter().map(|&(shader, scripted)| source(shader, scripted)).collect();
        check_code(&ArmCompiler { slang: &slang }, &canvases);
        let murrine = MurrineCompiler { slang: &slang, shaderc: &shaderc };
        check_code(&murrine, &canvases);
        let effects: Vec<_> = EFFECTS.iter().map(|&(shader, scripted)| EffectSource { shader: shader.into(), scripted }).collect();
        check_code(&ArmEffectCompiler { slang: &slang }, &effects);
        let murrine_effects = MurrineEffectCompiler { slang: &slang, shaderc: &shaderc };
        check_code(&murrine_effects, &effects);
        assert!(effects.iter().any(|effect| murrine_effects.compile(effect, &mut Vec::new()).unwrap().pilot.is_some()), "they should cover pilots");
        for effect in &effects {
            let info: serde_json::Value = serde_json::from_str(&murrine_effects.compile(effect, &mut Vec::new()).unwrap().json).unwrap();
            assert_eq!(info["root_bytes"], 4 * glassdeck_package::EFFECT_ROOT_WORDS, "the keyboard's root is the size the program reads");
        }
        let has_pilot = |&(shader, scripted): &(&str, bool)| {
            murrine.compile(&source(shader, scripted), &mut Vec::new()).unwrap().functions().iter().any(|function| function.pilot.is_some())
        };
        assert!(CANVASES.iter().any(has_pilot), "they should cover pilots");
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn murrine_draws_a_flat_colour_that_reads_no_root() {
        let native = crate::test_native();
        let (slang, shaderc) = (Slang::load(&native).unwrap(), Shaderc::in_folder(&native));
        let canvas = MurrineCompiler { slang: &slang, shaderc: &shaderc }
            .compile(&source("import glassdeck;\n[Canvas] float4 draw(Pixel p) { return float4(0.2, 0.4, 0.6, 1.0); }", false), &mut Vec::new())
            .unwrap();
        let effect = EffectSource { shader: "import glassdeck;\n[Effect] half4 glow(Press press, float2 local) { return half4(0.1h, 0.2h, 0.3h, 0.5h); }".into(), scripted: false };
        let effect = MurrineEffectCompiler { slang: &slang, shaderc: &shaderc }.compile(&effect, &mut Vec::new()).unwrap();
        for (function, words) in [(&canvas.functions()[0], glassdeck_package::CANVAS_ROOT_WORDS), (&effect, glassdeck_package::EFFECT_ROOT_WORDS)] {
            let program = Program::parse_with_pilot(&function.json, &function.vertex, &function.fragment, function.pilot.as_deref()).unwrap();
            assert_eq!(program.info.root_bytes, 0, "Slang leaves out a root nothing reads");
            assert!(program.root(&vec![0; words]).is_ok());
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_canvas_cant_read_files() {
        let native = crate::test_native();
        let slang = Slang::load(&native).unwrap();
        let scratch = Scratch::new("files");
        fs::create_dir_all(&scratch.0).unwrap();
        fs::write(scratch.0.join("secret.slang"), "static const float SECRET = 0.125;\n").unwrap();
        let path = scratch.0.join("secret").to_string_lossy().replace('\\', "/");
        let canvas = |start: &str, value: &str| {
            let shader = format!("import glassdeck;\n{start}\n[Canvas] float4 draw(Pixel p) {{ return float4(p.uv, {value}, 1.0); }}");
            ArmCompiler { slang: &slang }.compile(&source(&shader, false), &mut Vec::new())
        };
        assert!(canvas("", "0.125").is_ok());
        for load in [format!("#include \"{path}.slang\""), format!("import \"{path}\";"), format!("__include \"{path}\";")] {
            assert!(canvas(&load, "SECRET").is_err(), "{load} read it");
            assert!(canvas(&load, "0.125").is_err(), "{load} found it");
        }
    }
}
