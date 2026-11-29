//! A canvas's code for Murrine, beside its GL shaders. Only a package made for the keyboard
//! has it. It's kept out of the manifest, so a receiver that doesn't know about it still opens the package.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{Canvas, Package, PackageWriter};

/// Bump when the glue's root or inputs, or the compiler's JSON, change what the driver must do.
pub const MURRINE_VERSION: u32 = 3;
const INFO: &str = "murrine/info.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Info {
    version: u32,
    functions: usize,
}

/// One of a canvas's functions, as `glassdeck-shaderc` writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MurrineFunction {
    pub json: String,
    pub vertex: Vec<u8>,
    pub fragment: Vec<u8>,
    /// Runs once before a draw. The JSON says whether there must be one.
    pub pilot: Option<Vec<u8>>,
}

/// Every function of a canvas: its passes in drawing order, then the canvas itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MurrineCode {
    functions: Vec<MurrineFunction>,
}

fn names(n: usize) -> [String; 4] {
    ["json", "vert.bin", "frag.bin", "pilot.bin"].map(|kind| format!("murrine/{n}.{kind}"))
}

impl MurrineCode {
    pub fn new(canvas: &Canvas, functions: Vec<MurrineFunction>) -> Result<Self> {
        let needed = canvas.passes.len() + 1;
        ensure!(functions.len() == needed, "there's Murrine code for {} functions, but the canvas has {needed}", functions.len());
        Ok(Self { functions })
    }

    pub fn functions(&self) -> &[MurrineFunction] {
        &self.functions
    }

    pub fn write(&self, writer: &mut PackageWriter) -> Result<()> {
        let info = Info { version: MURRINE_VERSION, functions: self.functions.len() };
        writer.add_bytes(INFO, &serde_json::to_vec(&info)?)?;
        for (n, function) in self.functions.iter().enumerate() {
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

    /// `None` if `package` has none. An error means it has some, but this build can't use it.
    pub fn read(package: &Package, canvas: &Canvas) -> Result<Option<Self>> {
        let Some(info) = package.text(INFO)? else { return Ok(None) };
        let info: serde_json::Value = serde_json::from_str(&info).with_context(|| format!("reading {INFO}"))?;
        let version = info.get("version").and_then(serde_json::Value::as_u64);
        ensure!(version == Some(MURRINE_VERSION.into()), "the Murrine code is version {version:?}, not {MURRINE_VERSION}");
        let info: Info = serde_json::from_value(info).with_context(|| format!("reading {INFO}"))?;
        let functions = (0..info.functions)
            .map(|n| {
                let [json, vertex, fragment, pilot] = names(n);
                Ok(MurrineFunction {
                    json: package.text(&json)?.with_context(|| format!("there's no {json}"))?,
                    vertex: package.bytes(&vertex)?,
                    fragment: package.bytes(&fragment)?,
                    pilot: package.entry(&pilot).map(|_| package.bytes(&pilot)).transpose()?,
                })
            })
            .collect::<Result<_>>()?;
        Self::new(canvas, functions).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Scratch, manifest};
    use crate::{CANVAS_API, CanvasFiles, Content, Kind, Pass, RenderTarget, SHADER, TargetFormat, pass_shader};

    fn canvas() -> Canvas {
        let target = RenderTarget { name: "glow".into(), scale: 0.5, format: TargetFormat::Rgba16f, feedback: false };
        Canvas { api: CANVAS_API, scale: 0.5, frame_rate: 30, inputs: vec![], targets: vec![target], passes: vec![Pass { writes: "glow".into() }] }
    }

    fn function(n: u8) -> MurrineFunction {
        MurrineFunction { json: format!("{{\"n\": {n}}}"), vertex: vec![n; 16], fragment: vec![n, 0, 255, 13, 10], pilot: (n == 1).then(|| vec![9; 16]) }
    }

    fn code() -> MurrineCode {
        MurrineCode::new(&canvas(), vec![function(0), function(1)]).unwrap()
    }

    /// A package with the GL shaders, plus whatever `add` adds.
    fn package(scratch: &Scratch, add: impl FnOnce(&mut PackageWriter)) -> Package {
        let manifest = manifest("local.user.glow", Kind::Background(Content::Canvas(canvas())));
        let mut writer = PackageWriter::create(&scratch.0.join("canvas.deck"), manifest).unwrap();
        writer.add_bytes(SHADER, b"gl").unwrap();
        writer.add_bytes(&pass_shader(0), b"gl pass").unwrap();
        add(&mut writer);
        writer.finish().unwrap()
    }

    #[test]
    fn it_survives_packing_and_the_keyboards_copy() {
        let scratch = Scratch::new("murrine-round-trip");
        let package = package(&scratch, |writer| code().write(writer).unwrap());
        let copy = package.write_keyboard_copy(&scratch.0.join("keyboard.deck")).unwrap();
        for package in [&package, &copy] {
            assert_eq!(MurrineCode::read(package, &canvas()).unwrap(), Some(code()));
            assert_eq!(CanvasFiles::read(package).unwrap().fragment, "gl");
        }
    }

    #[test]
    fn the_manifest_is_the_same_with_or_without_it() {
        let (with, without) = (Scratch::new("murrine-with"), Scratch::new("murrine-without"));
        let with = package(&with, |writer| code().write(writer).unwrap());
        let without = package(&without, |_| {});
        assert_eq!(with.manifest(), without.manifest());
        assert_eq!(MurrineCode::read(&without, &canvas()).unwrap(), None);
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
        assert!(MurrineCode::new(&canvas(), vec![function(0)]).is_err());
        assert!(MurrineCode::new(&canvas(), vec![function(0), function(1), function(2)]).is_err());
    }
}
