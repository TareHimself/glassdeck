//! A vertex and fragment shader pair, as `native/glassdeck-shaderc` writes it. Its ABI.md documents
//! the JSON, and the ABI that `pipeline` and `draw` follow.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::stack::StackSize;

/// The GPU_ID register the shaders must be compiled for.
const GPU_ID: u32 = 0x7402_1000;
const VIEWPORT_BYTES: u32 = 24;
const POINTER_BYTES: u32 = 8;
/// Push uniforms are counted in pairs of words.
const PAIR_BYTES: u32 = 8;

pub struct Program {
    pub info: Info,
    pub vertex_code: Vec<u32>,
    pub fragment_code: Vec<u32>,
    /// What both stages' threads get
    pub stack: Option<StackSize>,
    pub pilot: Option<Pilot>,
}

/// A compute shader that runs once before a draw. It works out what's the same for every pixel, and
/// writes it after the viewport, where the fragment shader reads it as push uniforms.
pub struct Pilot {
    pub info: PilotInfo,
    pub code: Vec<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PilotInfo {
    code_bytes: u32,
    pub work_registers: u32,
    preload: Vec<u32>,
    pub push_uniforms: u32,
    pub results_offset: u32,
    result_words: u32,
}

impl Pilot {
    fn parse(info: PilotInfo, code_bytes: &[u8], program: &Info) -> Result<Self> {
        ensure!(info.preload.is_empty(), "a pilot can't start with anything in its registers");
        ensure!(
            info.push_uniforms * PAIR_BYTES == program.root_bytes + POINTER_BYTES,
            "a pilot's push uniforms aren't its root, then where its results go"
        );
        ensure!(
            info.results_offset == program.root_bytes + VIEWPORT_BYTES,
            "a pilot's results aren't right after the viewport"
        );
        let results_end = info.result_words.checked_mul(4).and_then(|bytes| bytes.checked_add(info.results_offset));
        ensure!(
            info.result_words > 0 && results_end == program.fragment.push_uniforms.checked_mul(PAIR_BYTES),
            "a pilot's results aren't what the fragment shader reads"
        );
        Ok(Self { code: code(code_bytes, info.code_bytes).context("pilot code")?, info })
    }

    /// `results` is where its results go, as a GPU address.
    pub fn push_uniforms(&self, root: Root, results: u64) -> Vec<u32> {
        [root.0, &[results as u32, (results >> 32) as u32]].concat()
    }
}

/// A draw's root as its program takes it: whole, or nothing when its shaders read none of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Root<'a>(&'a [u32]);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    gpu_id: u32,
    pub root_bytes: u32,
    viewport_offset: u32,
    pub varying_stride: u32,
    pub vertex: Vertex,
    pub fragment: Fragment,
    pilot: Option<PilotInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vertex {
    code_bytes: u32,
    pub work_registers: u32,
    pub preload: Vec<u32>,
    pub push_uniforms: u32,
    textures: TableUse,
    samplers: TableUse,
    tls_bytes: u32,
    pub contains_barrier: bool,
    pub varyings: Vec<Option<Varying>>,
    pub varying_shader: Option<VaryingShader>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaryingShader {
    pub offset: u32,
    pub work_registers: u32,
    pub preload: Vec<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fragment {
    code_bytes: u32,
    pub work_registers: u32,
    pub preload: Vec<u32>,
    pub push_uniforms: u32,
    pub textures: TableUse,
    pub samplers: TableUse,
    tls_bytes: u32,
    pub contains_barrier: bool,
    pub varyings: Vec<Option<Varying>>,
    pub colour_type: ValueType,
    pub can_discard: bool,
    pub can_forward_kill: bool,
    pub early_fragment_tests: bool,
    /// It reads flat varyings, which come from each triangle's first vertex.
    pub flat_shading: bool,
    pub wait_6: bool,
    pub wait_7: bool,
    pub messages: [Option<Message>; 2],
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TableUse {
    /// Entries its constant indices need
    pub count: u32,
    /// It also picks entries only known as it runs.
    pub dynamic: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    F16,
    F32,
    I16,
    I32,
    U16,
    U32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "buffer", rename_all = "lowercase", deny_unknown_fields)]
pub enum Varying {
    Position,
    General { location: u32, offset: u32, r#type: ValueType, components: u32 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Message {
    LdVar { varying: u32, r#type: ValueType, components: u32 },
    VarTex { varying: u32, texture: u32, r#type: ValueType, skip: bool, zero_lod: bool },
}

impl Program {
    /// Refuses what `pipeline` and `draw` can't run yet.
    pub fn parse(json: &str, vertex_code: &[u8], fragment_code: &[u8]) -> Result<Self> {
        Self::parse_with_pilot(json, vertex_code, fragment_code, None)
    }

    /// As `parse`, for a program that may have a pilot. The JSON must agree.
    pub fn parse_with_pilot(
        json: &str,
        vertex_code: &[u8],
        fragment_code: &[u8],
        pilot_code: Option<&[u8]>,
    ) -> Result<Self> {
        let mut info: Info = serde_json::from_str(json).context("reading a program's JSON")?;
        ensure!(
            info.gpu_id == GPU_ID,
            "a program is for GPU {:#x}, not {GPU_ID:#x}",
            info.gpu_id
        );
        ensure!(
            info.viewport_offset == info.root_bytes,
            "a program's viewport isn't right after its root"
        );
        let no_table = TableUse { count: 0, dynamic: false };
        for table in [&info.vertex.textures, &info.vertex.samplers] {
            ensure!(*table == no_table, "vertex shaders can't use textures yet");
        }
        let stack = StackSize::for_threads(info.vertex.tls_bytes.max(info.fragment.tls_bytes))?;
        let pilot = match (info.pilot.take(), pilot_code) {
            (Some(pilot), Some(code)) => Some(Pilot::parse(pilot, code, &info)?),
            (None, None) => None,
            (Some(_), None) => bail!("a program's pilot has no code"),
            (None, Some(_)) => bail!("there's pilot code, but the JSON has no pilot"),
        };
        Ok(Self {
            stack,
            pilot,
            vertex_code: code(vertex_code, info.vertex.code_bytes).context("vertex code")?,
            fragment_code: code(fragment_code, info.fragment.code_bytes).context("fragment code")?,
            info,
        })
    }

    /// Slang leaves out a root the shaders don't read, so then the program's is 0 bytes.
    pub fn root<'a>(&self, root: &'a [u32]) -> Result<Root<'a>> {
        match self.info.root_bytes as usize {
            0 => Ok(Root(&[])),
            bytes if bytes == size_of_val(root) => Ok(Root(root)),
            bytes => bail!("a root is {} bytes, but its program's is {bytes}", size_of_val(root)),
        }
    }

    /// The block both stages read: the root, then the viewport, whose top left is at `at`, then room
    /// for the pilot's results.
    pub fn push_uniforms(&self, root: Root, at: [u32; 2], size: [u32; 2]) -> Vec<u32> {
        let [x, y] = size.map(|side| side as f32 / 2.0);
        let [left, top] = at.map(|side| side as f32);
        let (scale, offset) = ([x, y, 1.0], [left + x, top + y, 0.0]);
        let viewport: Vec<u32> = scale.into_iter().chain(offset).map(f32::to_bits).collect();
        debug_assert_eq!(size_of_val(&viewport[..]), VIEWPORT_BYTES as usize);
        let results = self.pilot.as_ref().map_or(0, |pilot| pilot.info.result_words);
        [root.0, &viewport, &vec![0; results as usize]].concat()
    }
}

fn code(bytes: &[u8], expected: u32) -> Result<Vec<u32>> {
    ensure!(
        bytes.len() == expected as usize,
        "there are {} bytes, but the JSON says {expected}",
        bytes.len()
    );
    let (words, rest) = bytes.as_chunks::<4>();
    ensure!(!words.is_empty() && rest.is_empty(), "{} bytes isn't whole words", bytes.len());
    Ok(words.iter().map(|word| u32::from_le_bytes(*word)).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const JSON: &str = include_str!("../../../native/glassdeck-shaderc/compiled/triangle.json");
    const VERTEX: &[u8] =
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.vert.bin");
    const FRAGMENT: &[u8] =
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.frag.bin");

    pub fn triangle() -> Program {
        Program::parse(JSON, VERTEX, FRAGMENT).unwrap()
    }

    #[test]
    fn push_uniforms_are_the_root_then_the_viewport() {
        let program = triangle();
        let words = program.push_uniforms(program.root(&[1, 2, 3, 4, 5, 6]).unwrap(), [7, 9], [200, 120]);
        let viewport = [100.0f32, 60.0, 1.0, 107.0, 69.0, 0.0].map(f32::to_bits);
        assert_eq!(words[..6], [1, 2, 3, 4, 5, 6]);
        assert_eq!(words[6..], viewport);
        assert_eq!(words.len() as u32, program.info.vertex.push_uniforms * 2);
        assert!(program.root(&[1]).is_err());
    }

    /// The triangle, as Slang leaves it when its shaders read none of the root.
    fn rootless() -> Program {
        let json = JSON.replacen("\"root_bytes\": 24", "\"root_bytes\": 0", 1).replacen("\"viewport_offset\": 24", "\"viewport_offset\": 0", 1);
        let json = json.replacen("\"push_uniforms\": 6", "\"push_uniforms\": 3", 1);
        assert_eq!(json.matches(": 0,").count(), JSON.matches(": 0,").count() + 2);
        Program::parse(&json, VERTEX, FRAGMENT).unwrap()
    }

    #[test]
    fn a_program_that_reads_no_root_takes_any_root_as_none() {
        let program = rootless();
        let words = program.push_uniforms(program.root(&[1, 2, 3, 4, 5, 6]).unwrap(), [7, 9], [200, 120]);
        assert_eq!(words, [100.0f32, 60.0, 1.0, 107.0, 69.0, 0.0].map(f32::to_bits));
        assert_eq!(words.len() as u32, program.info.vertex.push_uniforms * 2);
    }

    const PILOT: &[u8] = &[7; 16];

    /// The triangle, with a fragment shader that also reads 4 words from a pilot.
    fn pilot_json() -> String {
        let pilot = r#", "pilot": {"code_bytes": 16, "work_registers": 32, "preload": [], "push_uniforms": 4, "results_offset": 48, "result_words": 4}}"#;
        let (vertex, fragment) = JSON.trim_end().strip_suffix('}').unwrap().split_once("\"fragment\"").unwrap();
        let changed = fragment.replacen("\"push_uniforms\": 3", "\"push_uniforms\": 8", 1);
        assert_ne!(changed, fragment);
        format!("{vertex}\"fragment\"{changed}{pilot}")
    }

    pub fn piloted() -> Program {
        Program::parse_with_pilot(&pilot_json(), VERTEX, FRAGMENT, Some(PILOT)).unwrap()
    }

    #[test]
    fn a_pilots_results_go_after_the_viewport() {
        let program = piloted();
        let root = program.root(&[1, 2, 3, 4, 5, 6]).unwrap();
        let words = program.push_uniforms(root, [0, 0], [200, 120]);
        assert_eq!(words.len() as u32, program.info.fragment.push_uniforms * 2);
        assert_eq!(words[12..], [0; 4]);
        let pilot = program.pilot.as_ref().unwrap();
        assert_eq!(pilot.info.results_offset, 12 * 4);
        assert_eq!(pilot.push_uniforms(root, 0x7_1234_5678), [1, 2, 3, 4, 5, 6, 0x1234_5678, 7]);
    }

    #[test]
    fn a_pilot_needs_its_code_and_a_layout_that_matches() {
        let json = pilot_json();
        let parse = |json: &str, pilot| Program::parse_with_pilot(json, VERTEX, FRAGMENT, pilot);
        assert!(parse(&json, None).is_err() && Program::parse(&json, VERTEX, FRAGMENT).is_err());
        assert!(parse(JSON, Some(PILOT)).is_err());
        assert!(parse(&json, Some(&PILOT[4..])).is_err());
        for (from, to) in [
            ("\"preload\": [], ", "\"preload\": [55], "),
            ("\"push_uniforms\": 4", "\"push_uniforms\": 3"),
            ("\"results_offset\": 48", "\"results_offset\": 24"),
            ("\"result_words\": 4", "\"result_words\": 6"),
            ("\"result_words\": 4", "\"result_words\": 4294967295"),
        ] {
            let (before, pilot) = json.split_once("\"pilot\"").unwrap();
            let changed = format!("{before}\"pilot\"{}", pilot.replacen(from, to, 1));
            assert_ne!(changed, json, "{from} isn't in the pilot's JSON");
            assert!(parse(&changed, Some(PILOT)).is_err(), "{to}");
        }
    }

    #[test]
    fn both_stages_share_the_bigger_stack() {
        assert_eq!(triangle().stack, None);
        let json = JSON.replacen("\"tls_bytes\": 0", "\"tls_bytes\": 192", 1);
        let json = json.replacen("\"tls_bytes\": 0", "\"tls_bytes\": 96", 1);
        let program = Program::parse(&json, VERTEX, FRAGMENT).unwrap();
        assert_eq!(program.stack, StackSize::for_threads(192).unwrap());
    }

    #[test]
    fn programs_we_cant_run_are_refused() {
        assert!(Program::parse(JSON, &VERTEX[4..], FRAGMENT).is_err());
        let changes = [
            ("\"gpu_id\": 1946292224", "\"gpu_id\": 1"),
            ("\"viewport_offset\": 24", "\"viewport_offset\": 32"),
            ("\"tls_bytes\": 0", "\"tls_bytes\": 5000"),
            ("\"textures\": {\"count\": 0", "\"textures\": {\"count\": 1"),
            ("\"root_bytes\"", "\"unknown\": 1, \"root_bytes\""),
        ];
        for (from, to) in changes {
            let json = JSON.replacen(from, to, 1);
            assert_ne!(json, JSON, "{from} isn't in the JSON");
            assert!(Program::parse(&json, VERTEX, FRAGMENT).is_err(), "{to}");
        }
    }
}
