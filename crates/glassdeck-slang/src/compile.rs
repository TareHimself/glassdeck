//! Compiles a canvas for each GPU driver, keeps the code so it's only compiled again when it has to be,
//! and makes `.board`s with it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use glassdeck_package::{ArmCode, Board, CanvasCode, CanvasSource, Deck, MurrineCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::pack::{CANVAS_SOURCE, compile_arm, compile_murrine};
use crate::shaderc::Shaderc;
use crate::{Slang, Source};

/// Compiles canvases for one GPU driver.
pub trait CanvasCompiler {
    type Code: Serialize + DeserializeOwned;
    const NAME: &'static str;
    /// Add 1 when anything that decides the code changes, so canvases are compiled again: Slang, our API or
    /// glue, what's done to Slang's output, the code's format, or for Murrine, glassdeck-shaderc or its
    /// options. `code_versions_match_the_code` notices most changes.
    const CODE_VERSION: u32;
    fn compile(&self, source: &CanvasSource) -> Result<Self::Code>;
}

/// GL shaders, which ARM's driver compiles on the keyboard
pub struct ArmCompiler<'a> {
    slang: &'a Slang,
}

impl CanvasCompiler for ArmCompiler<'_> {
    type Code = ArmCode;
    const NAME: &'static str = "arm";
    const CODE_VERSION: u32 = 2;

    fn compile(&self, source: &CanvasSource) -> Result<ArmCode> {
        compile_arm(self.slang, source, CANVAS_SOURCE)
    }
}

/// Code for the keyboard's GPU
pub struct MurrineCompiler<'a> {
    slang: &'a Slang,
    shaderc: &'a Shaderc,
}

impl CanvasCompiler for MurrineCompiler<'_> {
    type Code = MurrineCode;
    const NAME: &'static str = "murrine";
    const CODE_VERSION: u32 = 1;

    fn compile(&self, source: &CanvasSource) -> Result<MurrineCode> {
        let shader = Source { name: "canvas", path: CANVAS_SOURCE, text: &source.shader };
        let functions = compile_murrine(self.slang, shader, source.scripted)?
            .iter()
            .map(|function| self.shaderc.compile(function).with_context(|| format!("compiling {} for the keyboard's GPU", function.name)))
            .collect::<Result<_>>()?;
        Ok(MurrineCode::new(functions))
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
    fn get<C: CanvasCompiler>(&self, compiler: &C, source: &CanvasSource) -> Result<C::Code> {
        let path = self.folder.join(format!("{}-{}-{}.json", C::NAME, C::CODE_VERSION, source_hash(source)));
        match read_saved(&path) {
            Ok(Some(code)) => return Ok(code),
            Ok(None) => {}
            Err(e) => eprintln!("error: compiling again, as the saved code can't be used: {e:#}"),
        }
        let code = compiler.compile(source)?;
        if let Err(e) = self.save(&path, &code) {
            eprintln!("error: keeping compiled code: {e:#}");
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

fn source_hash(source: &CanvasSource) -> String {
    let scripted: &[u8] = if source.scripted { b"scripted\n" } else { b"unscripted\n" };
    hash(&[scripted, source.shader.as_bytes()].concat())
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
        let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA isn't set")?;
        let folder = PathBuf::from(local).join("Glassdeck").join("code");
        Ok(Self { slang: Slang::load(native)?, shaderc: Shaderc::in_folder(native), saved: SavedCode { folder } })
    }

    pub fn arm(&self, source: &CanvasSource) -> Result<ArmCode> {
        self.saved.get(&ArmCompiler { slang: &self.slang }, source)
    }

    pub fn murrine(&self, source: &CanvasSource) -> Result<MurrineCode> {
        self.saved.get(&MurrineCompiler { slang: &self.slang, shaderc: &self.shaderc }, source)
    }
}

/// Whether a board has code for Murrine. A canvas always has its GL shaders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MurrineBuild {
    NotACanvas,
    Built,
    /// It couldn't be compiled, so ARM's driver draws the canvas. This says why.
    Failed(String),
}

pub struct Built {
    pub board: Board,
    pub murrine: MurrineBuild,
}

/// Makes the keyboard's `.board` from a `.deck`. `compilers` are only loaded for a canvas.
pub fn build_board(deck: &Deck, out: &Path, compilers: impl FnOnce() -> Result<Compilers>) -> Result<Built> {
    let mut murrine = MurrineBuild::NotACanvas;
    let board = deck.write_board(out, |source| {
        let compilers = compilers()?;
        let arm = compilers.arm(source)?;
        let code = compilers.murrine(source);
        murrine = match &code {
            Ok(_) => MurrineBuild::Built,
            Err(e) => MurrineBuild::Failed(format!("{e:#}")),
        };
        Ok(CanvasCode { arm, murrine: code.ok() })
    })?;
    Ok(Built { board, murrine })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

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

    impl<const VERSION: u32> CanvasCompiler for Counting<VERSION> {
        type Code = String;
        const NAME: &'static str = "counting";
        const CODE_VERSION: u32 = VERSION;

        fn compile(&self, source: &CanvasSource) -> Result<String> {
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
                assert_eq!(saved.get(&first, &source(shader, scripted)).unwrap(), format!("1: {shader}"));
                assert_eq!(first.0.get(), n as u32 + 1);
            }
        }
        let second = Counting::<2>(Cell::new(0));
        assert_eq!(saved.get(&second, &source("a", false)).unwrap(), "2: a");
        assert_eq!((first.0.get(), second.0.get()), (3, 1));
        assert_eq!(scratch.files().len(), 4);
    }

    #[test]
    fn damaged_code_is_compiled_again_and_replaced() {
        let scratch = Scratch::new("damaged");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        saved.get(&compiler, &source("a", false)).unwrap();
        let path = scratch.files().remove(0);
        let good = fs::read(&path).unwrap();
        let mut changed = good.clone();
        *changed.last_mut().unwrap() ^= 1;
        for (n, bad) in [changed, good[..good.len() / 2].to_vec(), Vec::new(), vec![0xFF; 8]].into_iter().enumerate() {
            fs::write(&path, bad).unwrap();
            assert_eq!(saved.get(&compiler, &source("a", false)).unwrap(), "1: a");
            assert_eq!(compiler.0.get(), n as u32 + 2);
            assert_eq!(fs::read(&path).unwrap(), good);
        }
    }

    #[test]
    fn failures_arent_saved() {
        let scratch = Scratch::new("failed");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        assert!(saved.get(&compiler, &source("", false)).is_err());
        assert!(saved.get(&compiler, &source("", false)).is_err());
        assert_eq!(compiler.0.get(), 2);
        assert!(!scratch.0.exists());
    }

    #[test]
    fn only_so_much_code_is_kept() {
        let scratch = Scratch::new("oldest");
        let (saved, compiler) = (scratch.saved(), Counting::<1>(Cell::new(0)));
        for n in 0..MAX_SAVED + 3 {
            saved.get(&compiler, &source(&n.to_string(), false)).unwrap();
        }
        assert_eq!(scratch.files().len(), MAX_SAVED);
        let before = compiler.0.get();
        saved.get(&compiler, &source(&(MAX_SAVED + 2).to_string(), false)).unwrap();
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

    const RECORDED: &str = include_str!("../testdata/code-versions.txt");

    fn recorded(name: &str) -> &'static str {
        RECORDED.lines().find(|line| line.starts_with(&format!("{name} "))).unwrap_or("nothing")
    }

    /// Changing it can change every canvas's code, and the built-in gradient's.
    #[test]
    fn the_slang_api_was_checked_since_it_last_changed() {
        let module = include_str!("../slang/glassdeck.slang").replace("\r\n", "\n");
        assert_eq!(
            format!("slang-api {}", hash(module.as_bytes())),
            recorded("slang-api"),
            "run cargo test -p glassdeck-slang -- --ignored, do what it says, then put the new line in testdata/code-versions.txt"
        );
    }

    /// It can't tell what a change means, or see one that isn't in the text, so it only asks.
    #[test]
    fn the_api_version_was_chosen_since_the_api_last_changed() {
        use glassdeck_luau::standard::Standard;
        use glassdeck_luau_check::definitions;
        let standard = [Standard::All, Standard::Repeatable].map(Standard::definitions);
        let api = [
            include_str!("../slang/glassdeck.slang"),
            &standard[0],
            &standard[1],
            definitions::COMMON,
            definitions::KEYBOARD,
            definitions::CANVAS,
            definitions::HOST,
            definitions::FORWARDED_OPTIONS,
            definitions::OPTIONS_API,
            definitions::CURRENT,
            glassdeck_messages::wrapper_definitions(),
        ];
        let now = format!("{} {}", glassdeck_package::API, hash(api.join("\0").replace("\r\n", "\n").as_bytes()));
        assert_eq!(
            now,
            include_str!("../testdata/api-version.txt").trim_end(),
            "the API or its version changed. Choose its version as the README says (API in glassdeck-package), then put this line in testdata/api-version.txt"
        );
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn the_built_in_gradient_is_up_to_date() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../canvases/gradient");
        let native = crate::test_native();
        let scratch = Scratch::new("gradient");
        let deck = glassdeck_package::pack_folder(&folder, &scratch.0.join("gradient.deck"), None).unwrap();
        let built = build_board(&deck, &scratch.0.join("gradient.board"), || Compilers::load(&native)).unwrap();
        assert_eq!(built.murrine, MurrineBuild::Built);
        let now = fs::read(built.board.path().unwrap()).unwrap();
        let before = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../glassdeck-gpu/builtin/gradient.board")).unwrap();
        assert!(now == before, "build it again: glassdeck board canvases/gradient --out crates/glassdeck-gpu/builtin/gradient.board");
    }

    fn check_version<C: CanvasCompiler>(compiler: &C) {
        let codes: Vec<_> = CANVASES.iter().map(|&(shader, scripted)| compiler.compile(&source(shader, scripted)).unwrap()).collect();
        let now = format!("{} {} {}", C::NAME, C::CODE_VERSION, hash(&serde_json::to_vec(&codes).unwrap()));
        let before = recorded(C::NAME);
        assert_eq!(
            now, before,
            "if only the code changed, raise {}'s CODE_VERSION. Once it's raised, put the new line in testdata/code-versions.txt",
            C::NAME
        );
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn code_versions_match_the_code() {
        let native = crate::test_native();
        let (slang, shaderc) = (Slang::load(&native).unwrap(), Shaderc::in_folder(&native));
        check_version(&ArmCompiler { slang: &slang });
        let murrine = MurrineCompiler { slang: &slang, shaderc: &shaderc };
        check_version(&murrine);
        let has_pilot = |&(shader, scripted): &(&str, bool)| {
            murrine.compile(&source(shader, scripted)).unwrap().functions().iter().any(|function| function.pilot.is_some())
        };
        assert!(CANVASES.iter().any(has_pilot), "they should cover pilots");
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
            ArmCompiler { slang: &slang }.compile(&source(&shader, false))
        };
        assert!(canvas("", "0.125").is_ok());
        for load in [format!("#include \"{path}.slang\""), format!("import \"{path}\";"), format!("__include \"{path}\";")] {
            assert!(canvas(&load, "SECRET").is_err(), "{load} read it");
            assert!(canvas(&load, "0.125").is_err(), "{load} found it");
        }
    }
}
