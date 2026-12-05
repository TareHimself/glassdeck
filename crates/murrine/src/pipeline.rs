//! Renderer states, filled in as Mesa's `pan_shader_prepare_rsd` and PanVK do, for one RGBA8
//! target with no depth or stencil.

use anyhow::{Result, bail, ensure};

use crate::framebuffer::ImageFormat;
use crate::program::{Fragment, Message, Pilot, Program, ValueType, Varying};
use crate::texture::Tables;
use crate::v7::{
    Attribute, Blend, BlendEquation, BlendFixedFunction, BlendFunction, BlendOperandA,
    BlendOperandB, BlendOperandC, ComputePreload, DepthSource, Format, FragmentPreload, Func, InternalBlend,
    InternalConversion, LdVarPreload, MessagePreload, MessagePreloadRegisterFormat,
    MultisampleMisc, PixelFormat, PixelKill, Preload, RegisterFileFormat, RendererProperties,
    RendererState, RgbComponentOrder, SecondaryShaderOrMessagePreloads, Shader,
    ShaderRegisterAllocation, StagePreload, StencilMaskMisc, VertexPreload,
};

const STATE_WORDS: usize = RendererState::SIZE / 4;
const BLEND_WORDS: usize = Blend::SIZE / 4;
pub type VertexState = [u32; STATE_WORDS];
pub type PilotState = [u32; STATE_WORDS];
/// The renderer state, then its target's blending.
pub type FragmentState = [u32; STATE_WORDS + BLEND_WORDS];

/// The buffers varying descriptors read and write.
pub const GENERAL_BUFFER: u32 = 0;
pub const POSITION_BUFFER: u32 = 1;

/// The vertex shaders' state, for code at GPU address `code`.
pub fn vertex_state(program: &Program, code: u64) -> Result<VertexState> {
    let vertex = &program.info.vertex;
    let mut state = RendererState {
        shader: shader(code, &vertex.varyings),
        properties: RendererProperties {
            shader_contains_barrier: vertex.contains_barrier,
            shader_register_allocation: registers(vertex.work_registers),
            ..RendererProperties::default()
        },
        preload: vertex_preload(&vertex.preload, vertex.push_uniforms)?,
        ..RendererState::default()
    };
    if let Some(varying) = &vertex.varying_shader {
        state.properties.secondary_shader_register_allocation = registers(varying.work_registers);
        state.secondary_preload = vertex_preload(&varying.preload, vertex.push_uniforms)?;
        state.secondary_shader_or_message_preloads =
            SecondaryShaderOrMessagePreloads::SecondaryShader(code + u64::from(varying.offset));
    }
    Ok(state.pack()?)
}

/// A pilot's state, for code at GPU address `code`.
pub fn pilot_state(pilot: &Pilot, code: u64) -> Result<PilotState> {
    let state = RendererState {
        shader: shader(code, &[]),
        properties: RendererProperties {
            shader_register_allocation: registers(pilot.info.work_registers),
            ..RendererProperties::default()
        },
        preload: Preload {
            stage: StagePreload::Compute(ComputePreload::default()),
            uniform_count: pilot.info.push_uniforms,
        },
        ..RendererState::default()
    };
    Ok(state.pack()?)
}

/// How a draw's colours go onto what's already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blending {
    /// They replace it.
    Opaque,
    /// They go over it, with their colours already multiplied by their alpha.
    Premultiplied,
}

impl Blending {
    fn reads_target(self) -> bool {
        self == Self::Premultiplied
    }
}

/// The fragment shader's state, for code at GPU address `code` and a draw with the same `tables`.
pub fn fragment_state(
    program: &Program,
    target: ImageFormat,
    blending: Blending,
    tables: Option<&Tables>,
    code: u64,
) -> Result<FragmentState> {
    Tables::check(tables, program)?;
    let fragment = &program.info.fragment;
    let early = match fragment.early_fragment_tests {
        true => PixelKill::ForceEarly,
        false => PixelKill::WeakEarly,
    };
    let [first, second] = &fragment.messages;
    let state = RendererState {
        shader: Shader {
            texture_count: tables.map_or(0, |tables| tables.texture_count),
            sampler_count: tables.map_or(0, |tables| tables.sampler_count),
            ..shader(code, &fragment.varyings)
        },
        properties: RendererProperties {
            depth_source: DepthSource::FixedFunction,
            shader_contains_barrier: fragment.contains_barrier,
            shader_register_allocation: registers(fragment.work_registers),
            shader_modifies_coverage: fragment.can_discard,
            allow_forward_pixel_to_kill: fragment.can_forward_kill && !blending.reads_target(),
            allow_forward_pixel_to_be_killed: true,
            pixel_kill_operation: early,
            zs_update_operation: early,
            shader_wait_dependency_6: fragment.wait_6,
            shader_wait_dependency_7: fragment.wait_7,
            ..RendererProperties::default()
        },
        multisample_misc: MultisampleMisc {
            sample_mask: 0xffff,
            fixed_function_depth_range_fixed: true,
            shader_depth_range_fixed: true,
            depth_function: Func::Always,
            fixed_function_near_discard: true,
            fixed_function_far_discard: true,
            ..MultisampleMisc::default()
        },
        stencil_mask_misc: StencilMaskMisc {
            alpha_test_compare_function: Func::Always,
            ..StencilMaskMisc::default()
        },
        preload: fragment_preload(fragment)?,
        secondary_shader_or_message_preloads: SecondaryShaderOrMessagePreloads::MessagePreloads {
            message_preload_1: message(first.as_ref())?,
            message_preload_2: message(second.as_ref())?,
        },
        ..RendererState::default()
    };

    let mut words = [0; STATE_WORDS + BLEND_WORDS];
    let (state_words, blend_words) = words.split_at_mut(STATE_WORDS);
    state_words.copy_from_slice(&state.pack()?);
    blend_words.copy_from_slice(&blend(target, blending, fragment.colour_type)?.pack()?);
    Ok(words)
}

/// A stage's varying descriptors, in its shader's order.
pub fn varyings(varyings: &[Option<Varying>]) -> Result<Vec<u32>> {
    let mut words = Vec::new();
    for varying in varyings {
        let (buffer_index, offset, format) = match *varying {
            Some(Varying::Position) => (POSITION_BUFFER, 0, rgba(Format::Snap4)),
            Some(Varying::General { offset, r#type, components, .. }) => {
                let format = match (r#type, components) {
                    (ValueType::F32, 4) => rgba(Format::Rgba32F),
                    (ValueType::F32, 2) => missing_channels(Format::Rg32F),
                    (ValueType::U32, 1) => missing_channels(Format::R32Ui),
                    _ => bail!("varyings of {components} x {type:?} aren't supported yet"),
                };
                (GENERAL_BUFFER, i32::try_from(offset)?, format)
            }
            None => bail!("unused varyings aren't supported yet"),
        };
        let descriptor =
            Attribute { buffer_index, offset, offset_enable: false, ..Attribute::new(format) };
        words.extend(descriptor.pack()?);
    }
    Ok(words)
}

fn shader(code: u64, varyings: &[Option<Varying>]) -> Shader {
    Shader { shader: code, varying_count: varyings.len() as u32, ..Shader::default() }
}

fn registers(used: u32) -> ShaderRegisterAllocation {
    match used {
        0..=32 => ShaderRegisterAllocation::_32PerThread,
        _ => ShaderRegisterAllocation::_64PerThread,
    }
}

fn rgba(format: Format) -> PixelFormat {
    PixelFormat { format, order: RgbComponentOrder::Rgba, srgb: false }
}

/// For formats without all four channels: Mesa reads missing colours as 0, and a missing alpha as 1.
fn missing_channels(format: Format) -> PixelFormat {
    PixelFormat { order: RgbComponentOrder::Rgb1, ..rgba(format) }
}

fn vertex_preload(registers: &[u32], uniform_count: u32) -> Result<Preload> {
    let mut preload = VertexPreload::default();
    for register in registers {
        match register {
            58 => preload.position_result_address_lo = true,
            59 => preload.position_result_address_hi = true,
            61 => preload.vertex_id = true,
            62 => preload.instance_id = true,
            other => bail!("a vertex shader can't start with r{other}"),
        }
    }
    Ok(Preload { stage: StagePreload::Vertex(preload), uniform_count })
}

fn fragment_preload(fragment: &Fragment) -> Result<Preload> {
    let mut preload = FragmentPreload { coverage: true, ..FragmentPreload::default() };
    for register in &fragment.preload {
        match register {
            // The messages fill these.
            0..=7 => {}
            58 => preload.primitive_flags = true,
            59 => preload.fragment_position = true,
            60 => {}
            61 => preload.sample_mask_id = true,
            other => bail!("a fragment shader can't start with r{other}"),
        }
    }
    Ok(Preload { stage: StagePreload::Fragment(preload), uniform_count: fragment.push_uniforms })
}

fn message(message: Option<&Message>) -> Result<MessagePreload> {
    Ok(match message {
        None => MessagePreload::Disabled,
        Some(&Message::LdVar { varying, r#type, components }) => {
            MessagePreload::LdVar(LdVarPreload {
                varying_index: varying,
                register_format: match r#type {
                    ValueType::F32 => MessagePreloadRegisterFormat::F32,
                    ValueType::F16 => MessagePreloadRegisterFormat::F16,
                    other => bail!("a varying can't be preloaded as {other:?}"),
                },
                num_components: components,
            })
        }
        Some(Message::VarTex { .. }) => bail!("programs can't use textures yet"),
    })
}

/// Each channel is A + B * C, as Mesa's `pan_blend_to_fixed_function_equation` fills it in.
fn blend(target: ImageFormat, blending: Blending, colour: ValueType) -> Result<Blend> {
    ensure!(blending == Blending::Opaque || target.can_blend(), "{target:?} images can't be blended into");
    ensure!(colour == ValueType::F32, "shaders that output {colour:?} aren't supported yet");
    // Images that can't be blended into are kept in tiles as they are in memory.
    let in_tile = match target {
        ImageFormat::Rgba8 | ImageFormat::Bgra8 => Format::Rgba8Tb,
        ImageFormat::Rgba16F => Format::Rgba16F,
    };
    let conversion = InternalConversion {
        register_format: RegisterFileFormat::F32,
        ..InternalConversion::new(rgba(in_tile))
    };
    let target = BlendFixedFunction { num_comps: 4, ..BlendFixedFunction::new(conversion) };
    let source = BlendFunction { a: Some(BlendOperandA::Src), ..BlendFunction::default() };
    let (function, internal) = match blending {
        Blending::Opaque => (
            BlendFunction { b: BlendOperandB::Src, c: Some(BlendOperandC::Zero), ..source },
            InternalBlend::Opaque(target),
        ),
        Blending::Premultiplied => (
            BlendFunction {
                b: BlendOperandB::Dest,
                c: Some(BlendOperandC::SrcAlpha),
                invert_c: true,
                ..source
            },
            // Not alpha_zero_nop: a colour with no alpha still adds light.
            InternalBlend::FixedFunction(BlendFixedFunction { alpha_one_store: true, ..target }),
        ),
    };
    Ok(Blend {
        load_destination: blending.reads_target(),
        round_to_fb_precision: true,
        equation: BlendEquation { rgb: function, alpha: function, color_mask: 0b1111 },
        ..Blend::new(internal)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::tests::{piloted, triangle};

    #[test]
    fn the_triangles_vertex_state_has_both_its_shaders() {
        let program = triangle();
        let state = vertex_state(&program, 0x7_0000_1000).unwrap();
        assert_eq!(state[..4], [0x1000, 7, 0, 2 << 16]);
        assert_eq!(state[4], 2 << 12 | 2 << 14);
        assert_eq!(state[12] >> 15 & 0x7f, 6);
        assert_eq!(state[13] >> 15 & 0x7f, 6);
        let varying = program.info.vertex.varying_shader.as_ref().unwrap();
        assert_eq!(state[14..], [0x1000 + varying.offset, 7]);
    }

    #[test]
    fn a_pilots_state_only_has_its_code_registers_and_uniforms() {
        let pilot = piloted().pilot.unwrap();
        let state = pilot_state(&pilot, 0x7_0000_3000).unwrap();
        let mut expected = RendererState::default().pack().unwrap();
        let registers_32 = 2 << 12;
        expected[..2].copy_from_slice(&[0x3000, 7]);
        expected[4] |= registers_32;
        expected[12] |= 4 << 15;
        assert_eq!(state, expected);
    }

    #[test]
    fn the_triangles_fragment_state_is_followed_by_opaque_blending() {
        let state = fragment_state(&triangle(), ImageFormat::Rgba8, Blending::Opaque, None, 0x7_0000_2000)
            .unwrap();
        assert_eq!(state[..4], [0x2000, 7, 0, 1 << 16]);
        let weak_early = 2;
        let properties =
            2 << 8 | 2 << 12 | 1 << 19 | 1 << 20 | weak_early << 21 | weak_early << 23 | 1 << 30;
        assert_eq!(state[4], properties);
        assert_eq!(state[12] >> 15 & 0x7f, 3);

        let (tile_buffer_rgba8, f32_registers) = (237 << 12, 1 << 24);
        assert_eq!(state[16], 1 << 9 | 1 << 11);
        assert_eq!(state[17] >> 28, 0b1111);
        assert_eq!(state[18], 1 | 3 << 3);
        assert_eq!(state[19], tile_buffer_rgba8 | f32_registers);
    }

    #[test]
    fn premultiplied_blending_reads_the_target_and_never_hides_whats_behind() {
        let code = 0x7_0000_2000;
        let state =
            fragment_state(&triangle(), ImageFormat::Rgba8, Blending::Premultiplied, None, code)
                .unwrap();
        let allow_forward_pixel_to_kill = 1 << 19;
        assert_eq!(state[4] & allow_forward_pixel_to_kill, 0);

        let (load_destination, enable, round) = (1, 1 << 9, 1 << 11);
        assert_eq!(state[16], load_destination | enable | round);
        let (source, dest, inverted_source_alpha) = (2, 3 << 4, 5 << 8 | 1 << 11);
        let function = source | dest | inverted_source_alpha;
        assert_eq!(state[17], function | function << 12 | 0b1111 << 28);
        let (fixed_function, four_components, alpha_one_store) = (2, 3 << 3, 1 << 6);
        assert_eq!(state[18], fixed_function | four_components | alpha_one_store);
    }

    #[test]
    fn an_rgba16f_target_only_changes_what_colours_are_converted_to() {
        let state = |target| {
            fragment_state(&triangle(), target, Blending::Opaque, None, 0x7_0000_2000).unwrap()
        };
        let (rgba8, rgba16f) = (state(ImageFormat::Rgba8), state(ImageFormat::Rgba16F));
        assert_eq!(rgba8[..19], rgba16f[..19]);
        let f32_registers = 1 << 24;
        assert_eq!(rgba16f[19], 223 << 12 | f32_registers);
    }

    #[test]
    fn an_rgba16f_target_cant_be_blended_into() {
        let blending = Blending::Premultiplied;
        assert!(fragment_state(&triangle(), ImageFormat::Rgba16F, blending, None, 0x2000).is_err());
    }

    #[test]
    fn each_stage_has_its_own_varyings() {
        let info = triangle().info;
        let (snap_4, rgba32f) = (94 << 22, 191 << 22);
        assert_eq!(
            varyings(&info.vertex.varyings).unwrap(),
            [POSITION_BUFFER | snap_4, 0, GENERAL_BUFFER | rgba32f, 0]
        );
        assert_eq!(
            varyings(&info.fragment.varyings).unwrap(),
            [GENERAL_BUFFER | rgba32f, 0]
        );
        assert!(varyings(&[None]).is_err());
    }
}
