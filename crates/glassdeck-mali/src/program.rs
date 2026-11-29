//! A vertex and fragment shader pair, as `native/glassdeck-shaderc` writes it. Its README documents
//! the JSON, and the ABI that `pipeline` and `draw` follow.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::stack::StackSize;

/// The GPU_ID register the shaders must be compiled for.
const GPU_ID: u32 = 0x7402_1000;
const VIEWPORT_BYTES: u32 = 24;

pub struct Program {
    pub info: Info,
    pub vertex_code: Vec<u32>,
    pub fragment_code: Vec<u32>,
    /// What both stages' threads get
    pub stack: Option<StackSize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    gpu_id: u32,
    pub root_bytes: u32,
    viewport_offset: u32,
    pub varying_stride: u32,
    pub vertex: Vertex,
    pub fragment: Fragment,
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
        let info: Info = serde_json::from_str(json).context("reading a program's JSON")?;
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
        Ok(Self {
            stack,
            vertex_code: code(vertex_code, info.vertex.code_bytes).context("vertex code")?,
            fragment_code: code(fragment_code, info.fragment.code_bytes).context("fragment code")?,
            info,
        })
    }

    /// The block both stages read: the root, then the viewport, whose top left is at `at`.
    pub fn push_uniforms(&self, root: &[u32], at: [u32; 2], size: [u32; 2]) -> Result<Vec<u32>> {
        let bytes = size_of_val(root);
        ensure!(
            bytes == self.info.root_bytes as usize,
            "a root is {bytes} bytes, but its program's is {}",
            self.info.root_bytes
        );
        let [x, y] = size.map(|side| side as f32 / 2.0);
        let [left, top] = at.map(|side| side as f32);
        let (scale, offset) = ([x, y, 1.0], [left + x, top + y, 0.0]);
        let viewport: Vec<u32> = scale.into_iter().chain(offset).map(f32::to_bits).collect();
        debug_assert_eq!(size_of_val(&viewport[..]), VIEWPORT_BYTES as usize);
        Ok([root, &viewport].concat())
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
        let words = program.push_uniforms(&[1, 2, 3, 4, 5, 6], [7, 9], [200, 120]).unwrap();
        let viewport = [100.0f32, 60.0, 1.0, 107.0, 69.0, 0.0].map(f32::to_bits);
        assert_eq!(words[..6], [1, 2, 3, 4, 5, 6]);
        assert_eq!(words[6..], viewport);
        assert_eq!(words.len() as u32, program.info.vertex.push_uniforms * 2);
        assert!(program.push_uniforms(&[1], [0, 0], [200, 120]).is_err());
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
