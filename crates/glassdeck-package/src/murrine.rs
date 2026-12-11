//! A canvas's code for Murrine, beside its GL shaders in a `.board`.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::format::BoardFormat;
use crate::{Board, Canvas, PackageWriter};

/// The fingerprints of what the Murrine compilers make from glassdeck-slang's sample canvases and
/// effects, which its `code_fingerprints_are_recorded` keeps up to date
pub const MURRINE_CANVAS_CODE: u32 = 0x49c1_62f5;
pub const MURRINE_EFFECT_CODE: u32 = 0xed39_472b;
/// Murrine code in a `.board` is from compilers with these fingerprints, which the keyboard's driver
/// takes only if they're its own.
pub const MURRINE_CODE: u32 = MURRINE_CANVAS_CODE ^ MURRINE_EFFECT_CODE.rotate_left(16);
const INFO: &str = "murrine/info.json";

/// Whether `board` has Murrine code.
pub(crate) fn is_in(board: &Board) -> bool {
    board.entry(INFO).is_some()
}
/// Each file of code. The biggest in the repo is about 8 KB.
const MAX_CODE_LEN: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Info {
    version: u32,
    functions: usize,
}

/// One of a canvas's functions, as `glassdeck-shaderc` writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MurrineFunction {
    pub json: String,
    pub vertex: Vec<u8>,
    pub fragment: Vec<u8>,
    /// Runs once before a draw. The JSON says whether there must be one.
    pub pilot: Option<Vec<u8>>,
}

/// Every function of a canvas: its passes in drawing order, then the canvas itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MurrineCode {
    functions: Vec<MurrineFunction>,
}

fn names(n: usize) -> [String; 4] {
    ["json", "vert.bin", "frag.bin", "pilot.bin"].map(|kind| format!("murrine/{n}.{kind}"))
}

/// Whether `name` is code a board with this canvas can hold.
pub(crate) fn may_hold(canvas: &Canvas, name: &str) -> bool {
    name == INFO || (0..=canvas.passes.len()).any(|n| names(n).iter().any(|known| known == name))
}

/// Whether `name` is code a shader effect's board can hold: its one function.
pub(crate) fn may_hold_effect(name: &str) -> bool {
    name == INFO || names(0).iter().any(|known| known == name)
}

/// A shader effect's one function.
pub(crate) fn write_effect(function: &MurrineFunction, writer: &mut PackageWriter<BoardFormat>) -> Result<()> {
    write_functions(std::slice::from_ref(function), writer)
}

pub(crate) fn read_effect(package: &Board) -> Result<MurrineFunction> {
    let mut functions = read_functions(package, 1)?;
    Ok(functions.pop().expect("read one function"))
}

fn write_functions(functions: &[MurrineFunction], writer: &mut PackageWriter<BoardFormat>) -> Result<()> {
    let info = Info { version: MURRINE_CODE, functions: functions.len() };
    writer.add_bytes(INFO, &serde_json::to_vec(&info)?)?;
    for (n, function) in functions.iter().enumerate() {
        let [json, vertex, fragment, pilot] = names(n);
        writer.add_bytes(&json, function.json.as_bytes())?;
        writer.add_bytes(&vertex, &function.vertex)?;
        writer.add_bytes(&fragment, &function.fragment)?;
        if let Some(code) = &function.pilot {
            writer.add_bytes(&pilot, code)?;
        }
    }
    Ok(())
}

/// `needed` functions, numbered from 0.
fn read_functions(package: &Board, needed: usize) -> Result<Vec<MurrineFunction>> {
    let info = package.text(INFO)?.context("the board has no code for Murrine")?;
    let info: serde_json::Value = serde_json::from_str(&info).with_context(|| format!("reading {INFO}"))?;
    let version = info.get("version").and_then(serde_json::Value::as_u64);
    ensure!(version == Some(MURRINE_CODE.into()), "the Murrine code is version {version:?}, not {MURRINE_CODE}");
    let info: Info = serde_json::from_value(info).with_context(|| format!("reading {INFO}"))?;
    ensure!(info.functions == needed, "there's Murrine code for {} functions, but it needs {needed}", info.functions);
    let code = |name: &str| {
        let entry = package.entry(name).with_context(|| format!("there's no {name}"))?;
        ensure!(entry.len <= MAX_CODE_LEN, "{name} is too large");
        package.read_entry(entry)
    };
    (0..needed)
        .map(|n| {
            let [json, vertex, fragment, pilot] = names(n);
            Ok(MurrineFunction {
                json: package.text(&json)?.with_context(|| format!("there's no {json}"))?,
                vertex: code(&vertex)?,
                fragment: code(&fragment)?,
                pilot: package.entry(&pilot).map(|_| code(&pilot)).transpose()?,
            })
        })
        .collect()
}

impl MurrineCode {
    pub fn new(functions: Vec<MurrineFunction>) -> Self {
        Self { functions }
    }

    fn check(&self, canvas: &Canvas) -> Result<()> {
        let (has, needed) = (self.functions.len(), canvas.passes.len() + 1);
        ensure!(has == needed, "there's Murrine code for {has} functions, but the canvas has {needed}");
        Ok(())
    }

    pub fn functions(&self) -> &[MurrineFunction] {
        &self.functions
    }

    /// `canvas`: the one it's for.
    pub(crate) fn write(&self, canvas: &Canvas, writer: &mut PackageWriter<BoardFormat>) -> Result<()> {
        self.check(canvas)?;
        write_functions(&self.functions, writer)
    }

    pub fn read(package: &Board, canvas: &Canvas) -> Result<Self> {
        Ok(Self { functions: read_functions(package, canvas.passes.len() + 1)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Scratch, board_json, manifest};
    use crate::{CanvasFiles, Content, Kind, Pass, RenderTarget, SHADER, TargetFormat, pass_shader};

    fn canvas() -> Canvas {
        let target = RenderTarget { name: "glow".into(), scale: 0.5, format: TargetFormat::Rgba16f, feedback: false };
        Canvas { scale: 0.5, frame_rate: 30, inputs: vec![], targets: vec![target], passes: vec![Pass { writes: "glow".into() }] }
    }

    fn function(n: u8) -> MurrineFunction {
        MurrineFunction { json: format!("{{\"n\": {n}}}"), vertex: vec![n; 16], fragment: vec![n, 0, 255, 13, 10], pilot: (n == 1).then(|| vec![9; 16]) }
    }

    fn code() -> MurrineCode {
        MurrineCode::new(vec![function(0), function(1)])
    }

    /// A board with the GL shaders, plus whatever `add` adds.
    fn package(scratch: &Scratch, add: impl FnOnce(&mut PackageWriter<BoardFormat>)) -> Board {
        let manifest = manifest("local.user.glow", Kind::Background(Content::Canvas(canvas())));
        let mut writer = PackageWriter::create(&scratch.0.join("canvas.board"), &board_json(manifest)).unwrap();
        writer.add_bytes(SHADER, b"gl").unwrap();
        writer.add_bytes(&pass_shader(0), b"gl pass").unwrap();
        add(&mut writer);
        writer.finish().unwrap()
    }

    #[test]
    fn it_survives_packing() {
        let scratch = Scratch::new("murrine-round-trip");
        let package = package(&scratch, |writer| code().write(&canvas(), writer).unwrap());
        assert_eq!(MurrineCode::read(&package, &canvas()).unwrap(), code());
        assert_eq!(CanvasFiles::read(&package).unwrap().fragment, "gl");
    }

    #[test]
    fn only_code_for_the_canvass_functions_fits() {
        for held in [INFO, "murrine/0.json", "murrine/1.vert.bin", "murrine/1.pilot.bin"] {
            assert!(may_hold(&canvas(), held), "{held}");
        }
        for other in ["murrine/2.json", "murrine/0.asm", "murrine/", "mali/0.json", "murrine/../shader.essl"] {
            assert!(!may_hold(&canvas(), other), "{other}");
        }
    }

    #[test]
    fn too_many_functions_or_too_much_code_is_refused_unread() {
        let many = Scratch::new("murrine-many");
        let many = package(&many, |writer| writer.add_bytes(INFO, format!("{{\"version\": {MURRINE_CODE}, \"functions\": 4000000000}}").as_bytes()).unwrap());
        assert!(MurrineCode::read(&many, &canvas()).unwrap_err().to_string().contains("4000000000 functions"));
        let large = Scratch::new("murrine-large");
        let mut code = code();
        code.functions[0].vertex = vec![0; MAX_CODE_LEN as usize + 1];
        let large = package(&large, |writer| code.write(&canvas(), writer).unwrap());
        assert!(MurrineCode::read(&large, &canvas()).unwrap_err().to_string().contains("too large"));
    }

    #[test]
    fn the_manifest_is_the_same_with_or_without_it() {
        let (with, without) = (Scratch::new("murrine-with"), Scratch::new("murrine-without"));
        let with = package(&with, |writer| code().write(&canvas(), writer).unwrap());
        let without = package(&without, |_| {});
        assert_eq!(with.manifest(), without.manifest());
        let error = MurrineCode::read(&without, &canvas()).unwrap_err().to_string();
        assert!(error.contains("no code for Murrine"), "{error}");
    }

    #[test]
    fn code_for_another_version_or_with_parts_missing_is_an_error() {
        let another = Scratch::new("murrine-version");
        let another = package(&another, |writer| {
            writer.add_bytes(INFO, b"{\"version\": 1, \"old\": true}").unwrap();
        });
        let error = MurrineCode::read(&another, &canvas()).unwrap_err().to_string();
        assert!(error.contains("version Some(1)"), "{error}");

        let incomplete = Scratch::new("murrine-incomplete");
        let incomplete = package(&incomplete, |writer| {
            writer.add_bytes(INFO, b"{\"version\": 3, \"functions\": 2}").unwrap();
            writer.add_bytes("murrine/0.json", b"{}").unwrap();
            writer.add_bytes("murrine/0.vert.bin", b"v").unwrap();
        });
        assert!(MurrineCode::read(&incomplete, &canvas()).is_err());
    }

    #[test]
    fn every_function_needs_code() {
        for count in [0, 1, 3] {
            assert!(MurrineCode::new((0..count).map(function).collect()).check(&canvas()).is_err());
        }
        assert!(code().check(&canvas()).is_ok());
    }
}
