//! Reads the types in golden.txt. genxml/generate.py writes this file: don't edit it.

use murrine::v7::*;

use crate::Raw;

pub const CASES: &[&str] = &[
    "full|Attribute",
    "default|Attribute",
    "full|Attribute Buffer",
    "default|Attribute Buffer",
    "chosen|Attribute Buffer",
    "full|Attribute Buffer Continuation NPOT",
    "default|Attribute Buffer Continuation NPOT",
    "full|Attribute Buffer Continuation 3D",
    "default|Attribute Buffer Continuation 3D",
    "full|Blend Equation",
    "default|Blend Equation",
    "full|Blend Shader",
    "default|Blend Shader",
    "full|Internal Conversion",
    "default|Internal Conversion",
    "full|Blend Fixed-Function",
    "default|Blend Fixed-Function",
    "full|Internal Blend",
    "default|Internal Blend",
    "full|Blend",
    "default|Blend",
    "full|Invocation",
    "default|Invocation",
    "full|Primitive",
    "default|Primitive",
    "full|Draw",
    "default|Draw",
    "full|Surface With Stride",
    "default|Surface With Stride",
    "full|Multiplanar Surface",
    "default|Multiplanar Surface",
    "full|Sampler",
    "default|Sampler",
    "full|Texture",
    "default|Texture",
    "full|Renderer Properties",
    "default|Renderer Properties",
    "full|Preload",
    "default|Preload",
    "chosen|Preload",
    "full|Shader",
    "default|Shader",
    "full|Multisample, Misc",
    "default|Multisample, Misc",
    "full|Stencil Mask, Misc",
    "default|Stencil Mask, Misc",
    "full|Stencil",
    "default|Stencil",
    "full|Message Preload",
    "default|Message Preload",
    "chosen|Message Preload",
    "full|Renderer State",
    "default|Renderer State",
    "chosen|Renderer State",
    "full|Uniform Buffer",
    "default|Uniform Buffer",
    "full|Viewport",
    "default|Viewport",
    "full|Local Storage",
    "default|Local Storage",
    "full|RT Buffer",
    "default|RT Buffer",
    "full|Framebuffer Parameters",
    "default|Framebuffer Parameters",
    "full|CRC",
    "default|CRC",
    "full|ZS Target",
    "default|ZS Target",
    "full|AFBC ZS Target",
    "default|AFBC ZS Target",
    "full|S Target",
    "default|S Target",
    "full|ZS CRC Extension",
    "default|ZS CRC Extension",
    "full|RT Clear",
    "default|RT Clear",
    "full|RGB Render Target",
    "default|RGB Render Target",
    "full|YUV Render Target",
    "default|YUV Render Target",
    "full|AFBC RGB Render Target",
    "default|AFBC RGB Render Target",
    "full|AFBC YUV Render Target",
    "default|AFBC YUV Render Target",
    "full|Render Target",
    "default|Render Target",
    "full|Tiler Heap",
    "default|Tiler Heap",
    "full|Tiler Weights",
    "default|Tiler Weights",
    "full|Tiler State",
    "default|Tiler State",
    "full|Tiler Context",
    "default|Tiler Context",
    "full|Framebuffer pointer",
    "default|Framebuffer pointer",
    "full|Job Header",
    "default|Job Header",
    "full|Fragment Job Payload",
    "default|Fragment Job Payload",
    "full|Write Value Job Payload",
    "default|Write Value Job Payload",
    "full|Cache Flush Job Payload",
    "default|Cache Flush Job Payload",
    "full|Compute Job Parameters",
    "default|Compute Job Parameters",
    "full|Primitive Size",
    "default|Primitive Size",
    "chosen|Primitive Size",
    "full|Tiler Pointer",
    "default|Tiler Pointer",
    "full|Framebuffer",
    "default|Framebuffer",
    "full|Fragment Job",
    "default|Fragment Job",
    "full|Write Value Job",
    "default|Write Value Job",
    "full|Cache Flush Job",
    "default|Cache Flush Job",
    "full|Compute Job",
    "default|Compute Job",
    "full|Tiler Job",
    "default|Tiler Job",
    "full|Indexed Vertex Job",
    "default|Indexed Vertex Job",
];

#[expect(clippy::too_many_lines, reason = "a table, with a line for each entry")]
pub fn pack(case: &str, raw: &mut Raw) -> Result<Vec<u32>, PackError> {
    match case {
        "full|Attribute" => full_attribute(raw).pack().map(Vec::from),
        "default|Attribute" => default_attribute(raw).pack().map(Vec::from),
        "full|Attribute Buffer" => full_attribute_buffer(raw).pack().map(Vec::from),
        "default|Attribute Buffer" => default_attribute_buffer(raw).pack().map(Vec::from),
        "chosen|Attribute Buffer" => chosen_attribute_buffer(raw).pack().map(Vec::from),
        "full|Attribute Buffer Continuation NPOT" => {
            full_attribute_buffer_continuation_npot(raw).pack().map(Vec::from)
        }
        "default|Attribute Buffer Continuation NPOT" => {
            default_attribute_buffer_continuation_npot(raw).pack().map(Vec::from)
        }
        "full|Attribute Buffer Continuation 3D" => {
            full_attribute_buffer_continuation_3d(raw).pack().map(Vec::from)
        }
        "default|Attribute Buffer Continuation 3D" => {
            default_attribute_buffer_continuation_3d(raw).pack().map(Vec::from)
        }
        "full|Blend Equation" => full_blend_equation(raw).pack().map(Vec::from),
        "default|Blend Equation" => default_blend_equation(raw).pack().map(Vec::from),
        "full|Blend Shader" => full_blend_shader(raw).pack().map(Vec::from),
        "default|Blend Shader" => default_blend_shader(raw).pack().map(Vec::from),
        "full|Internal Conversion" => full_internal_conversion(raw).pack().map(Vec::from),
        "default|Internal Conversion" => default_internal_conversion(raw).pack().map(Vec::from),
        "full|Blend Fixed-Function" => full_blend_fixed_function(raw).pack().map(Vec::from),
        "default|Blend Fixed-Function" => default_blend_fixed_function(raw).pack().map(Vec::from),
        "full|Internal Blend" => full_internal_blend(raw).pack().map(Vec::from),
        "default|Internal Blend" => default_internal_blend(raw).pack().map(Vec::from),
        "full|Blend" => full_blend(raw).pack().map(Vec::from),
        "default|Blend" => default_blend(raw).pack().map(Vec::from),
        "full|Invocation" => full_invocation(raw).pack().map(Vec::from),
        "default|Invocation" => default_invocation(raw).pack().map(Vec::from),
        "full|Primitive" => full_primitive(raw).pack().map(Vec::from),
        "default|Primitive" => default_primitive(raw).pack().map(Vec::from),
        "full|Draw" => full_draw(raw).pack().map(Vec::from),
        "default|Draw" => default_draw(raw).pack().map(Vec::from),
        "full|Surface With Stride" => full_surface_with_stride(raw).pack().map(Vec::from),
        "default|Surface With Stride" => default_surface_with_stride(raw).pack().map(Vec::from),
        "full|Multiplanar Surface" => full_multiplanar_surface(raw).pack().map(Vec::from),
        "default|Multiplanar Surface" => default_multiplanar_surface(raw).pack().map(Vec::from),
        "full|Sampler" => full_sampler(raw).pack().map(Vec::from),
        "default|Sampler" => default_sampler(raw).pack().map(Vec::from),
        "full|Texture" => full_texture(raw).pack().map(Vec::from),
        "default|Texture" => default_texture(raw).pack().map(Vec::from),
        "full|Renderer Properties" => full_renderer_properties(raw).pack().map(Vec::from),
        "default|Renderer Properties" => default_renderer_properties(raw).pack().map(Vec::from),
        "full|Preload" => full_preload(raw).pack().map(Vec::from),
        "default|Preload" => default_preload(raw).pack().map(Vec::from),
        "chosen|Preload" => chosen_preload(raw).pack().map(Vec::from),
        "full|Shader" => full_shader(raw).pack().map(Vec::from),
        "default|Shader" => default_shader(raw).pack().map(Vec::from),
        "full|Multisample, Misc" => full_multisample_misc(raw).pack().map(Vec::from),
        "default|Multisample, Misc" => default_multisample_misc(raw).pack().map(Vec::from),
        "full|Stencil Mask, Misc" => full_stencil_mask_misc(raw).pack().map(Vec::from),
        "default|Stencil Mask, Misc" => default_stencil_mask_misc(raw).pack().map(Vec::from),
        "full|Stencil" => full_stencil(raw).pack().map(Vec::from),
        "default|Stencil" => default_stencil(raw).pack().map(Vec::from),
        "full|Message Preload" => full_message_preload(raw).pack().map(Vec::from),
        "default|Message Preload" => default_message_preload(raw).pack().map(Vec::from),
        "chosen|Message Preload" => chosen_message_preload(raw).pack().map(Vec::from),
        "full|Renderer State" => full_renderer_state(raw).pack().map(Vec::from),
        "default|Renderer State" => default_renderer_state(raw).pack().map(Vec::from),
        "chosen|Renderer State" => chosen_renderer_state(raw).pack().map(Vec::from),
        "full|Uniform Buffer" => full_uniform_buffer(raw).pack().map(Vec::from),
        "default|Uniform Buffer" => default_uniform_buffer(raw).pack().map(Vec::from),
        "full|Viewport" => full_viewport(raw).pack().map(Vec::from),
        "default|Viewport" => default_viewport(raw).pack().map(Vec::from),
        "full|Local Storage" => full_local_storage(raw).pack().map(Vec::from),
        "default|Local Storage" => default_local_storage(raw).pack().map(Vec::from),
        "full|RT Buffer" => full_rt_buffer(raw).pack().map(Vec::from),
        "default|RT Buffer" => default_rt_buffer(raw).pack().map(Vec::from),
        "full|Framebuffer Parameters" => full_framebuffer_parameters(raw).pack().map(Vec::from),
        "default|Framebuffer Parameters" => {
            default_framebuffer_parameters(raw).pack().map(Vec::from)
        }
        "full|CRC" => full_crc(raw).pack().map(Vec::from),
        "default|CRC" => default_crc(raw).pack().map(Vec::from),
        "full|ZS Target" => full_zs_target(raw).pack().map(Vec::from),
        "default|ZS Target" => default_zs_target(raw).pack().map(Vec::from),
        "full|AFBC ZS Target" => full_afbc_zs_target(raw).pack().map(Vec::from),
        "default|AFBC ZS Target" => default_afbc_zs_target(raw).pack().map(Vec::from),
        "full|S Target" => full_s_target(raw).pack().map(Vec::from),
        "default|S Target" => default_s_target(raw).pack().map(Vec::from),
        "full|ZS CRC Extension" => full_zs_crc_extension(raw).pack().map(Vec::from),
        "default|ZS CRC Extension" => default_zs_crc_extension(raw).pack().map(Vec::from),
        "full|RT Clear" => full_rt_clear(raw).pack().map(Vec::from),
        "default|RT Clear" => default_rt_clear(raw).pack().map(Vec::from),
        "full|RGB Render Target" => full_rgb_render_target(raw).pack().map(Vec::from),
        "default|RGB Render Target" => default_rgb_render_target(raw).pack().map(Vec::from),
        "full|YUV Render Target" => full_yuv_render_target(raw).pack().map(Vec::from),
        "default|YUV Render Target" => default_yuv_render_target(raw).pack().map(Vec::from),
        "full|AFBC RGB Render Target" => full_afbc_rgb_render_target(raw).pack().map(Vec::from),
        "default|AFBC RGB Render Target" => {
            default_afbc_rgb_render_target(raw).pack().map(Vec::from)
        }
        "full|AFBC YUV Render Target" => full_afbc_yuv_render_target(raw).pack().map(Vec::from),
        "default|AFBC YUV Render Target" => {
            default_afbc_yuv_render_target(raw).pack().map(Vec::from)
        }
        "full|Render Target" => full_render_target(raw).pack().map(Vec::from),
        "default|Render Target" => default_render_target(raw).pack().map(Vec::from),
        "full|Tiler Heap" => full_tiler_heap(raw).pack().map(Vec::from),
        "default|Tiler Heap" => default_tiler_heap(raw).pack().map(Vec::from),
        "full|Tiler Weights" => full_tiler_weights(raw).pack().map(Vec::from),
        "default|Tiler Weights" => default_tiler_weights(raw).pack().map(Vec::from),
        "full|Tiler State" => full_tiler_state(raw).pack().map(Vec::from),
        "default|Tiler State" => default_tiler_state(raw).pack().map(Vec::from),
        "full|Tiler Context" => full_tiler_context(raw).pack().map(Vec::from),
        "default|Tiler Context" => default_tiler_context(raw).pack().map(Vec::from),
        "full|Framebuffer pointer" => full_framebuffer_pointer(raw).pack().map(Vec::from),
        "default|Framebuffer pointer" => default_framebuffer_pointer(raw).pack().map(Vec::from),
        "full|Job Header" => full_job_header(raw).pack().map(Vec::from),
        "default|Job Header" => default_job_header(raw).pack().map(Vec::from),
        "full|Fragment Job Payload" => full_fragment_job_payload(raw).pack().map(Vec::from),
        "default|Fragment Job Payload" => default_fragment_job_payload(raw).pack().map(Vec::from),
        "full|Write Value Job Payload" => full_write_value_job_payload(raw).pack().map(Vec::from),
        "default|Write Value Job Payload" => {
            default_write_value_job_payload(raw).pack().map(Vec::from)
        }
        "full|Cache Flush Job Payload" => full_cache_flush_job_payload(raw).pack().map(Vec::from),
        "default|Cache Flush Job Payload" => {
            default_cache_flush_job_payload(raw).pack().map(Vec::from)
        }
        "full|Compute Job Parameters" => full_compute_job_parameters(raw).pack().map(Vec::from),
        "default|Compute Job Parameters" => {
            default_compute_job_parameters(raw).pack().map(Vec::from)
        }
        "full|Primitive Size" => full_primitive_size(raw).pack().map(Vec::from),
        "default|Primitive Size" => default_primitive_size(raw).pack().map(Vec::from),
        "chosen|Primitive Size" => chosen_primitive_size(raw).pack().map(Vec::from),
        "full|Tiler Pointer" => full_tiler_pointer(raw).pack().map(Vec::from),
        "default|Tiler Pointer" => default_tiler_pointer(raw).pack().map(Vec::from),
        "full|Framebuffer" => full_framebuffer(raw).pack().map(Vec::from),
        "default|Framebuffer" => default_framebuffer(raw).pack().map(Vec::from),
        "full|Fragment Job" => full_fragment_job(raw).pack().map(Vec::from),
        "default|Fragment Job" => default_fragment_job(raw).pack().map(Vec::from),
        "full|Write Value Job" => full_write_value_job(raw).pack().map(Vec::from),
        "default|Write Value Job" => default_write_value_job(raw).pack().map(Vec::from),
        "full|Cache Flush Job" => full_cache_flush_job(raw).pack().map(Vec::from),
        "default|Cache Flush Job" => default_cache_flush_job(raw).pack().map(Vec::from),
        "full|Compute Job" => full_compute_job(raw).pack().map(Vec::from),
        "default|Compute Job" => default_compute_job(raw).pack().map(Vec::from),
        "full|Tiler Job" => full_tiler_job(raw).pack().map(Vec::from),
        "default|Tiler Job" => default_tiler_job(raw).pack().map(Vec::from),
        "full|Indexed Vertex Job" => full_indexed_vertex_job(raw).pack().map(Vec::from),
        "default|Indexed Vertex Job" => default_indexed_vertex_job(raw).pack().map(Vec::from),
        other => panic!("unknown case {other}"),
    }
}

pub const FACTS: &[(&str, usize)] = &[
    ("size|Attribute", Attribute::SIZE),
    ("align|Attribute", Attribute::ALIGN),
    ("size|Attribute Buffer", AttributeBuffer::SIZE),
    ("align|Attribute Buffer", AttributeBuffer::ALIGN),
    ("size|Attribute Buffer Continuation NPOT", AttributeBufferContinuationNpot::SIZE),
    ("align|Attribute Buffer Continuation NPOT", 0),
    ("size|Attribute Buffer Continuation 3D", AttributeBufferContinuation3D::SIZE),
    ("align|Attribute Buffer Continuation 3D", 0),
    ("size|Blend Equation", BlendEquation::SIZE),
    ("align|Blend Equation", 0),
    ("size|Blend Shader", BlendShader::SIZE),
    ("align|Blend Shader", 0),
    ("size|Internal Conversion", InternalConversion::SIZE),
    ("align|Internal Conversion", 0),
    ("size|Blend Fixed-Function", BlendFixedFunction::SIZE),
    ("align|Blend Fixed-Function", 0),
    ("size|Internal Blend", InternalBlend::SIZE),
    ("align|Internal Blend", 0),
    ("size|Blend", Blend::SIZE),
    ("align|Blend", Blend::ALIGN),
    ("size|Invocation", Invocation::SIZE),
    ("align|Invocation", 0),
    ("size|Primitive", Primitive::SIZE),
    ("align|Primitive", 0),
    ("size|Draw", Draw::SIZE),
    ("align|Draw", Draw::ALIGN),
    ("size|Surface With Stride", SurfaceWithStride::SIZE),
    ("align|Surface With Stride", SurfaceWithStride::ALIGN),
    ("size|Multiplanar Surface", MultiplanarSurface::SIZE),
    ("align|Multiplanar Surface", MultiplanarSurface::ALIGN),
    ("size|Sampler", Sampler::SIZE),
    ("align|Sampler", Sampler::ALIGN),
    ("size|Texture", Texture::SIZE),
    ("align|Texture", Texture::ALIGN),
    ("size|Renderer Properties", RendererProperties::SIZE),
    ("align|Renderer Properties", 0),
    ("size|Preload", Preload::SIZE),
    ("align|Preload", 0),
    ("size|Shader", Shader::SIZE),
    ("align|Shader", 0),
    ("size|Multisample, Misc", MultisampleMisc::SIZE),
    ("align|Multisample, Misc", 0),
    ("size|Stencil Mask, Misc", StencilMaskMisc::SIZE),
    ("align|Stencil Mask, Misc", 0),
    ("size|Stencil", Stencil::SIZE),
    ("align|Stencil", 0),
    ("size|Message Preload", MessagePreload::SIZE),
    ("align|Message Preload", 0),
    ("size|Renderer State", RendererState::SIZE),
    ("align|Renderer State", RendererState::ALIGN),
    ("size|Uniform Buffer", UniformBuffer::SIZE),
    ("align|Uniform Buffer", UniformBuffer::ALIGN),
    ("size|Viewport", Viewport::SIZE),
    ("align|Viewport", Viewport::ALIGN),
    ("size|Local Storage", LocalStorage::SIZE),
    ("align|Local Storage", LocalStorage::ALIGN),
    ("size|RT Buffer", RtBuffer::SIZE),
    ("align|RT Buffer", 0),
    ("size|Framebuffer Parameters", FramebufferParameters::SIZE),
    ("align|Framebuffer Parameters", 0),
    ("size|CRC", Crc::SIZE),
    ("align|CRC", Crc::ALIGN),
    ("size|ZS Target", ZsTarget::SIZE),
    ("align|ZS Target", ZsTarget::ALIGN),
    ("size|AFBC ZS Target", AfbcZsTarget::SIZE),
    ("align|AFBC ZS Target", AfbcZsTarget::ALIGN),
    ("size|S Target", STarget::SIZE),
    ("align|S Target", STarget::ALIGN),
    ("size|ZS CRC Extension", ZsCrcExtension::SIZE),
    ("align|ZS CRC Extension", ZsCrcExtension::ALIGN),
    ("size|RT Clear", RtClear::SIZE),
    ("align|RT Clear", 0),
    ("size|RGB Render Target", RgbRenderTarget::SIZE),
    ("align|RGB Render Target", RgbRenderTarget::ALIGN),
    ("size|YUV Render Target", YuvRenderTarget::SIZE),
    ("align|YUV Render Target", YuvRenderTarget::ALIGN),
    ("size|AFBC RGB Render Target", AfbcRgbRenderTarget::SIZE),
    ("align|AFBC RGB Render Target", AfbcRgbRenderTarget::ALIGN),
    ("size|AFBC YUV Render Target", AfbcYuvRenderTarget::SIZE),
    ("align|AFBC YUV Render Target", AfbcYuvRenderTarget::ALIGN),
    ("size|Render Target", RenderTarget::SIZE),
    ("align|Render Target", RenderTarget::ALIGN),
    ("size|Tiler Heap", TilerHeap::SIZE),
    ("align|Tiler Heap", TilerHeap::ALIGN),
    ("size|Tiler Weights", TilerWeights::SIZE),
    ("align|Tiler Weights", 0),
    ("size|Tiler State", TilerState::SIZE),
    ("align|Tiler State", 0),
    ("size|Tiler Context", TilerContext::SIZE),
    ("align|Tiler Context", TilerContext::ALIGN),
    ("size|Framebuffer pointer", FramebufferPointer::SIZE),
    ("align|Framebuffer pointer", 0),
    ("size|Job Header", JobHeader::SIZE),
    ("align|Job Header", JobHeader::ALIGN),
    ("size|Fragment Job Payload", FragmentJobPayload::SIZE),
    ("align|Fragment Job Payload", 0),
    ("size|Write Value Job Payload", WriteValueJobPayload::SIZE),
    ("align|Write Value Job Payload", 0),
    ("size|Cache Flush Job Payload", CacheFlushJobPayload::SIZE),
    ("align|Cache Flush Job Payload", 0),
    ("size|Compute Job Parameters", ComputeJobParameters::SIZE),
    ("align|Compute Job Parameters", 0),
    ("size|Primitive Size", PrimitiveSize::SIZE),
    ("align|Primitive Size", 0),
    ("size|Tiler Pointer", TilerPointer::SIZE),
    ("align|Tiler Pointer", 0),
    ("size|Framebuffer", Framebuffer::SIZE),
    ("align|Framebuffer", Framebuffer::ALIGN),
    ("size|Fragment Job", FragmentJob::SIZE),
    ("align|Fragment Job", FragmentJob::ALIGN),
    ("size|Write Value Job", WriteValueJob::SIZE),
    ("align|Write Value Job", WriteValueJob::ALIGN),
    ("size|Cache Flush Job", CacheFlushJob::SIZE),
    ("align|Cache Flush Job", CacheFlushJob::ALIGN),
    ("size|Compute Job", ComputeJob::SIZE),
    ("align|Compute Job", ComputeJob::ALIGN),
    ("size|Tiler Job", TilerJob::SIZE),
    ("align|Tiler Job", TilerJob::ALIGN),
    ("size|Indexed Vertex Job", IndexedVertexJob::SIZE),
    ("align|Indexed Vertex Job", IndexedVertexJob::ALIGN),
    ("offset|Framebuffer|Parameters", Framebuffer::PARAMETERS_OFFSET),
    ("offset|Framebuffer|Padding", Framebuffer::PADDING_OFFSET),
    ("offset|Fragment Job|Header", FragmentJob::HEADER_OFFSET),
    ("offset|Fragment Job|Payload", FragmentJob::PAYLOAD_OFFSET),
    ("offset|Write Value Job|Header", WriteValueJob::HEADER_OFFSET),
    ("offset|Write Value Job|Payload", WriteValueJob::PAYLOAD_OFFSET),
    ("offset|Cache Flush Job|Header", CacheFlushJob::HEADER_OFFSET),
    ("offset|Cache Flush Job|Payload", CacheFlushJob::PAYLOAD_OFFSET),
    ("offset|Compute Job|Header", ComputeJob::HEADER_OFFSET),
    ("offset|Compute Job|Invocation", ComputeJob::INVOCATION_OFFSET),
    ("offset|Compute Job|Parameters", ComputeJob::PARAMETERS_OFFSET),
    ("offset|Compute Job|Draw", ComputeJob::DRAW_OFFSET),
    ("offset|Tiler Job|Header", TilerJob::HEADER_OFFSET),
    ("offset|Tiler Job|Invocation", TilerJob::INVOCATION_OFFSET),
    ("offset|Tiler Job|Primitive", TilerJob::PRIMITIVE_OFFSET),
    ("offset|Tiler Job|Primitive Size", TilerJob::PRIMITIVE_SIZE_OFFSET),
    ("offset|Tiler Job|Tiler", TilerJob::TILER_OFFSET),
    ("offset|Tiler Job|Padding", TilerJob::PADDING_OFFSET),
    ("offset|Tiler Job|Draw", TilerJob::DRAW_OFFSET),
    ("offset|Indexed Vertex Job|Header", IndexedVertexJob::HEADER_OFFSET),
    ("offset|Indexed Vertex Job|Invocation", IndexedVertexJob::INVOCATION_OFFSET),
    ("offset|Indexed Vertex Job|Primitive", IndexedVertexJob::PRIMITIVE_OFFSET),
    ("offset|Indexed Vertex Job|Primitive Size", IndexedVertexJob::PRIMITIVE_SIZE_OFFSET),
    ("offset|Indexed Vertex Job|Tiler", IndexedVertexJob::TILER_OFFSET),
    ("offset|Indexed Vertex Job|Padding", IndexedVertexJob::PADDING_OFFSET),
    ("offset|Indexed Vertex Job|Fragment Draw", IndexedVertexJob::FRAGMENT_DRAW_OFFSET),
    ("offset|Indexed Vertex Job|Vertex Draw", IndexedVertexJob::VERTEX_DRAW_OFFSET),
    (
        "constant|Blend Fixed-Function|RT|MALI_BIFROST_BLEND_MAX_RT",
        BlendFixedFunction::RT_MALI_BIFROST_BLEND_MAX_RT as usize,
    ),
    (
        "constant|Invocation|Thread group split|Min efficient",
        Invocation::THREAD_GROUP_SPLIT_MIN_EFFICIENT as usize,
    ),
    (
        "constant|Local Storage|WLS Instances|No Workgroup Mem",
        LocalStorage::WLS_INSTANCES_NO_WORKGROUP_MEM as usize,
    ),
    ("enum|Attribute Type|1D", AttributeType::_1D as usize),
    ("enum|Attribute Type|1D POT Divisor", AttributeType::_1DPotDivisor as usize),
    ("enum|Attribute Type|1D Modulus", AttributeType::_1DModulus as usize),
    ("enum|Attribute Type|1D NPOT Divisor", AttributeType::_1DNpotDivisor as usize),
    ("enum|Attribute Type|3D Linear", AttributeType::_3DLinear as usize),
    ("enum|Attribute Type|3D Interleaved", AttributeType::_3DInterleaved as usize),
    (
        "enum|Attribute Type|1D Primitive Index Buffer",
        AttributeType::_1DPrimitiveIndexBuffer as usize,
    ),
    (
        "enum|Attribute Type|1D POT Divisor Write Reduction",
        AttributeType::_1DPotDivisorWriteReduction as usize,
    ),
    (
        "enum|Attribute Type|1D Modulus Write Reduction",
        AttributeType::_1DModulusWriteReduction as usize,
    ),
    (
        "enum|Attribute Type|1D NPOT Divisor Write Reduction",
        AttributeType::_1DNpotDivisorWriteReduction as usize,
    ),
    ("enum|Attribute Type|Continuation", AttributeType::Continuation as usize),
    ("enum|Channel|R", Channel::R as usize),
    ("enum|Channel|G", Channel::G as usize),
    ("enum|Channel|B", Channel::B as usize),
    ("enum|Channel|A", Channel::A as usize),
    ("enum|Channel|0", Channel::_0 as usize),
    ("enum|Channel|1", Channel::_1 as usize),
    ("enum|Depth Source|Minimum", DepthSource::Minimum as usize),
    ("enum|Depth Source|Maximum", DepthSource::Maximum as usize),
    ("enum|Depth Source|Fixed function", DepthSource::FixedFunction as usize),
    ("enum|Depth Source|Shader", DepthSource::Shader as usize),
    ("enum|Job Type|Not started", JobType::NotStarted as usize),
    ("enum|Job Type|Null", JobType::Null as usize),
    ("enum|Job Type|Write value", JobType::WriteValue as usize),
    ("enum|Job Type|Cache flush", JobType::CacheFlush as usize),
    ("enum|Job Type|Compute", JobType::Compute as usize),
    ("enum|Job Type|Vertex", JobType::Vertex as usize),
    ("enum|Job Type|Geometry", JobType::Geometry as usize),
    ("enum|Job Type|Tiler", JobType::Tiler as usize),
    ("enum|Job Type|Fused", JobType::Fused as usize),
    ("enum|Job Type|Fragment", JobType::Fragment as usize),
    ("enum|Job Type|Indexed Vertex", JobType::IndexedVertex as usize),
    ("enum|Draw Mode|None", DrawMode::None as usize),
    ("enum|Draw Mode|Points", DrawMode::Points as usize),
    ("enum|Draw Mode|Lines", DrawMode::Lines as usize),
    ("enum|Draw Mode|Line strip", DrawMode::LineStrip as usize),
    ("enum|Draw Mode|Line loop", DrawMode::LineLoop as usize),
    ("enum|Draw Mode|Triangles", DrawMode::Triangles as usize),
    ("enum|Draw Mode|Triangle strip", DrawMode::TriangleStrip as usize),
    ("enum|Draw Mode|Triangle fan", DrawMode::TriangleFan as usize),
    ("enum|Draw Mode|Polygon", DrawMode::Polygon as usize),
    ("enum|Draw Mode|Quads", DrawMode::Quads as usize),
    ("enum|Exception Access|None", ExceptionAccess::None as usize),
    ("enum|Exception Access|Execute", ExceptionAccess::Execute as usize),
    ("enum|Exception Access|Read", ExceptionAccess::Read as usize),
    ("enum|Exception Access|Write", ExceptionAccess::Write as usize),
    ("enum|Func|Never", Func::Never as usize),
    ("enum|Func|Less", Func::Less as usize),
    ("enum|Func|Equal", Func::Equal as usize),
    ("enum|Func|Lequal", Func::Lequal as usize),
    ("enum|Func|Greater", Func::Greater as usize),
    ("enum|Func|Not Equal", Func::NotEqual as usize),
    ("enum|Func|Gequal", Func::Gequal as usize),
    ("enum|Func|Always", Func::Always as usize),
    ("enum|Format|ETC2 RGB8", Format::Etc2Rgb8 as usize),
    ("enum|Format|ETC2 R11 UNORM", Format::Etc2R11Unorm as usize),
    ("enum|Format|ETC2 RGBA8", Format::Etc2Rgba8 as usize),
    ("enum|Format|ETC2 RG11 UNORM", Format::Etc2Rg11Unorm as usize),
    ("enum|Format|R4A4 UNORM", Format::R4A4Unorm as usize),
    ("enum|Format|A4R4 UNORM", Format::A4R4Unorm as usize),
    ("enum|Format|BC1 UNORM", Format::Bc1Unorm as usize),
    ("enum|Format|BC2 UNORM", Format::Bc2Unorm as usize),
    ("enum|Format|BC3 UNORM", Format::Bc3Unorm as usize),
    ("enum|Format|BC4 UNORM", Format::Bc4Unorm as usize),
    ("enum|Format|BC4 SNORM", Format::Bc4Snorm as usize),
    ("enum|Format|BC5 UNORM", Format::Bc5Unorm as usize),
    ("enum|Format|BC5 SNORM", Format::Bc5Snorm as usize),
    ("enum|Format|BC6H UF16", Format::Bc6HUf16 as usize),
    ("enum|Format|BC6H SF16", Format::Bc6HSf16 as usize),
    ("enum|Format|BC7 UNORM", Format::Bc7Unorm as usize),
    ("enum|Format|ETC2 R11 SNORM", Format::Etc2R11Snorm as usize),
    ("enum|Format|ETC2 RG11 SNORM", Format::Etc2Rg11Snorm as usize),
    ("enum|Format|ETC2 RGB8A1", Format::Etc2Rgb8A1 as usize),
    ("enum|Format|ASTC 3D LDR", Format::Astc3DLdr as usize),
    ("enum|Format|ASTC 3D HDR", Format::Astc3DHdr as usize),
    ("enum|Format|ASTC 2D LDR", Format::Astc2DLdr as usize),
    ("enum|Format|ASTC 2D HDR", Format::Astc2DHdr as usize),
    ("enum|Format|R8A8 UNORM", Format::R8A8Unorm as usize),
    ("enum|Format|A8R8 UNORM", Format::A8R8Unorm as usize),
    ("enum|Format|A8 UNORM", Format::A8Unorm as usize),
    ("enum|Format|RAW10", Format::Raw10 as usize),
    ("enum|Format|RAW12", Format::Raw12 as usize),
    ("enum|Format|R8G8B8G8", Format::R8G8B8G8 as usize),
    ("enum|Format|G8R8G8B8", Format::G8R8G8B8 as usize),
    ("enum|Format|YUV8", Format::Yuv8 as usize),
    ("enum|Format|YUVA8", Format::Yuva8 as usize),
    ("enum|Format|YUYV8", Format::Yuyv8 as usize),
    ("enum|Format|VYUY8", Format::Vyuy8 as usize),
    ("enum|Format|Y8 UV8 422", Format::Y8Uv8_422 as usize),
    ("enum|Format|Y8 U8 V8 422", Format::Y8U8V8_422 as usize),
    ("enum|Format|Y8 UV8 420", Format::Y8Uv8_420 as usize),
    ("enum|Format|Y8 U8 V8 420", Format::Y8U8V8_420 as usize),
    ("enum|Format|YUV10 A2", Format::Yuv10A2 as usize),
    ("enum|Format|A2 YUV10", Format::A2Yuv10 as usize),
    ("enum|Format|YUYAAYVYAA", Format::Yuyaayvyaa as usize),
    ("enum|Format|YUYV10", Format::Yuyv10 as usize),
    ("enum|Format|VYUY10", Format::Vyuy10 as usize),
    ("enum|Format|Y10 UV10 422", Format::Y10Uv10_422 as usize),
    ("enum|Format|Y10 UV10 420", Format::Y10Uv10_420 as usize),
    ("enum|Format|YUV16", Format::Yuv16 as usize),
    ("enum|Format|YUVA16", Format::Yuva16 as usize),
    ("enum|Format|YUYV16", Format::Yuyv16 as usize),
    ("enum|Format|VYUY16", Format::Vyuy16 as usize),
    ("enum|Format|Y10X6 U10X6V10X6 422", Format::Y10X6U10X6V10X6_422 as usize),
    ("enum|Format|Y16 UV16 422", Format::Y16Uv16_422 as usize),
    ("enum|Format|Y10X6 U10X6V10X6 420", Format::Y10X6U10X6V10X6_420 as usize),
    ("enum|Format|Y16 UV16 420", Format::Y16Uv16_420 as usize),
    ("enum|Format|Y8 UV8 BL 422", Format::Y8Uv8Bl422 as usize),
    ("enum|Format|Y8 UV8 BL 420", Format::Y8Uv8Bl420 as usize),
    ("enum|Format|CUSTOM YUV 2", Format::CustomYuv2 as usize),
    ("enum|Format|CUSTOM YUV 3", Format::CustomYuv3 as usize),
    ("enum|Format|CUSTOM YUV 4", Format::CustomYuv4 as usize),
    ("enum|Format|CUSTOM YUV 5", Format::CustomYuv5 as usize),
    ("enum|Format|ASTC 2D NARROW", Format::Astc2DNarrow as usize),
    ("enum|Format|ASTC 3D NARROW", Format::Astc3DNarrow as usize),
    ("enum|Format|RGB565", Format::Rgb565 as usize),
    ("enum|Format|RGB5 A1 UNORM", Format::Rgb5A1Unorm as usize),
    ("enum|Format|A1 BGR5 UNORM", Format::A1Bgr5Unorm as usize),
    ("enum|Format|RGB10 A2 UNORM", Format::Rgb10A2Unorm as usize),
    ("enum|Format|A2 BGR10 UNORM", Format::A2Bgr10Unorm as usize),
    ("enum|Format|RGB10 A2 SNORM", Format::Rgb10A2Snorm as usize),
    ("enum|Format|A2 BGR10 SNORM", Format::A2Bgr10Snorm as usize),
    ("enum|Format|RGB10 A2UI", Format::Rgb10A2Ui as usize),
    ("enum|Format|A2 BGR10UI", Format::A2Bgr10Ui as usize),
    ("enum|Format|RGB10 A2I", Format::Rgb10A2I as usize),
    ("enum|Format|A2 BGR10I", Format::A2Bgr10I as usize),
    ("enum|Format|Z16 UNORM", Format::Z16Unorm as usize),
    ("enum|Format|Z32", Format::Z32 as usize),
    ("enum|Format|Z24X8 UNORM", Format::Z24X8Unorm as usize),
    ("enum|Format|X8Z24", Format::X8Z24 as usize),
    ("enum|Format|X32 S8X24", Format::X32S8X24 as usize),
    ("enum|Format|X24S8 X32", Format::X24S8X32 as usize),
    ("enum|Format|R32 FIXED", Format::R32Fixed as usize),
    ("enum|Format|RG32 FIXED", Format::Rg32Fixed as usize),
    ("enum|Format|RGB32 FIXED", Format::Rgb32Fixed as usize),
    ("enum|Format|RGBA32 FIXED", Format::Rgba32Fixed as usize),
    ("enum|Format|X24S8", Format::X24S8 as usize),
    ("enum|Format|S8X24", Format::S8X24 as usize),
    ("enum|Format|Z32 X32", Format::Z32X32 as usize),
    ("enum|Format|X32 Z32", Format::X32Z32 as usize),
    ("enum|Format|R11F G11F B10F", Format::R11FG11FB10F as usize),
    ("enum|Format|B10F G11F R11F", Format::B10FG11FR11F as usize),
    ("enum|Format|R9F G9F B9F E5F", Format::R9FG9FB9FE5F as usize),
    ("enum|Format|E5F B9F G9F R9F", Format::E5FB9FG9FR9F as usize),
    ("enum|Format|S8", Format::S8 as usize),
    ("enum|Format|Snap 4", Format::Snap4 as usize),
    ("enum|Format|Constant", Format::Constant as usize),
    ("enum|Format|R8 SNORM", Format::R8Snorm as usize),
    ("enum|Format|R16 SNORM", Format::R16Snorm as usize),
    ("enum|Format|R32 SNORM", Format::R32Snorm as usize),
    ("enum|Format|RG4 SNORM", Format::Rg4Snorm as usize),
    ("enum|Format|RG8 SNORM", Format::Rg8Snorm as usize),
    ("enum|Format|RG16 SNORM", Format::Rg16Snorm as usize),
    ("enum|Format|RG32 SNORM", Format::Rg32Snorm as usize),
    ("enum|Format|RGB8 SNORM", Format::Rgb8Snorm as usize),
    ("enum|Format|RGB16 SNORM", Format::Rgb16Snorm as usize),
    ("enum|Format|RGB32 SNORM", Format::Rgb32Snorm as usize),
    ("enum|Format|RGBA2 SNORM", Format::Rgba2Snorm as usize),
    ("enum|Format|RGBA4 SNORM", Format::Rgba4Snorm as usize),
    ("enum|Format|RGBA8 SNORM", Format::Rgba8Snorm as usize),
    ("enum|Format|RGBA16 SNORM", Format::Rgba16Snorm as usize),
    ("enum|Format|RGBA32 SNORM", Format::Rgba32Snorm as usize),
    ("enum|Format|R8UI", Format::R8Ui as usize),
    ("enum|Format|R16UI", Format::R16Ui as usize),
    ("enum|Format|R32UI", Format::R32Ui as usize),
    ("enum|Format|RG4UI", Format::Rg4Ui as usize),
    ("enum|Format|RG8UI", Format::Rg8Ui as usize),
    ("enum|Format|RG16UI", Format::Rg16Ui as usize),
    ("enum|Format|RG32UI", Format::Rg32Ui as usize),
    ("enum|Format|RGB8UI", Format::Rgb8Ui as usize),
    ("enum|Format|RGB16UI", Format::Rgb16Ui as usize),
    ("enum|Format|RGB32UI", Format::Rgb32Ui as usize),
    ("enum|Format|RGBA2UI", Format::Rgba2Ui as usize),
    ("enum|Format|RGBA4UI", Format::Rgba4Ui as usize),
    ("enum|Format|RGBA8UI", Format::Rgba8Ui as usize),
    ("enum|Format|RGBA16UI", Format::Rgba16Ui as usize),
    ("enum|Format|RGBA32UI", Format::Rgba32Ui as usize),
    ("enum|Format|R8 UNORM", Format::R8Unorm as usize),
    ("enum|Format|R16 UNORM", Format::R16Unorm as usize),
    ("enum|Format|R32 UNORM", Format::R32Unorm as usize),
    ("enum|Format|R32F", Format::R32F as usize),
    ("enum|Format|RG4 UNORM", Format::Rg4Unorm as usize),
    ("enum|Format|RG8 UNORM", Format::Rg8Unorm as usize),
    ("enum|Format|RG16 UNORM", Format::Rg16Unorm as usize),
    ("enum|Format|RG32 UNORM", Format::Rg32Unorm as usize),
    ("enum|Format|RG32F", Format::Rg32F as usize),
    ("enum|Format|RGB8 UNORM", Format::Rgb8Unorm as usize),
    ("enum|Format|RGB16 UNORM", Format::Rgb16Unorm as usize),
    ("enum|Format|RGB32 UNORM", Format::Rgb32Unorm as usize),
    ("enum|Format|RGB32F", Format::Rgb32F as usize),
    ("enum|Format|RGBA2 UNORM", Format::Rgba2Unorm as usize),
    ("enum|Format|RGBA4 UNORM", Format::Rgba4Unorm as usize),
    ("enum|Format|RGBA8 UNORM", Format::Rgba8Unorm as usize),
    ("enum|Format|RGBA16 UNORM", Format::Rgba16Unorm as usize),
    ("enum|Format|RGBA32 UNORM", Format::Rgba32Unorm as usize),
    ("enum|Format|RGBA32F", Format::Rgba32F as usize),
    ("enum|Format|R8I", Format::R8I as usize),
    ("enum|Format|R16I", Format::R16I as usize),
    ("enum|Format|R32I", Format::R32I as usize),
    ("enum|Format|R16F", Format::R16F as usize),
    ("enum|Format|RG4I", Format::Rg4I as usize),
    ("enum|Format|RG8I", Format::Rg8I as usize),
    ("enum|Format|RG16I", Format::Rg16I as usize),
    ("enum|Format|RG32I", Format::Rg32I as usize),
    ("enum|Format|RG16F", Format::Rg16F as usize),
    ("enum|Format|RGB8I", Format::Rgb8I as usize),
    ("enum|Format|RGB16I", Format::Rgb16I as usize),
    ("enum|Format|RGB32I", Format::Rgb32I as usize),
    ("enum|Format|RGB16F", Format::Rgb16F as usize),
    ("enum|Format|RGBA2I", Format::Rgba2I as usize),
    ("enum|Format|RGBA4I", Format::Rgba4I as usize),
    ("enum|Format|RGBA8I", Format::Rgba8I as usize),
    ("enum|Format|RGBA16I", Format::Rgba16I as usize),
    ("enum|Format|RGBA32I", Format::Rgba32I as usize),
    ("enum|Format|RGBA16F", Format::Rgba16F as usize),
    ("enum|Format|RGB5 A1 AU", Format::Rgb5A1Au as usize),
    ("enum|Format|RGB5 A1 PU", Format::Rgb5A1Pu as usize),
    ("enum|Format|R5G6B5 AU", Format::R5G6B5Au as usize),
    ("enum|Format|R5G6B5 PU", Format::R5G6B5Pu as usize),
    ("enum|Format|Snap4 V", Format::Snap4V as usize),
    ("enum|Format|R32F RTZ", Format::R32FRtz as usize),
    ("enum|Format|RGBA4 AU", Format::Rgba4Au as usize),
    ("enum|Format|RGBA4 PU", Format::Rgba4Pu as usize),
    ("enum|Format|RGBA8 TB", Format::Rgba8Tb as usize),
    ("enum|Format|RGB10 A2 TB", Format::Rgb10A2Tb as usize),
    ("enum|Format|RG32F RTZ", Format::Rg32FRtz as usize),
    ("enum|Format|Tess Vertex Pack", Format::TessVertexPack as usize),
    ("enum|Format|RGB8 A2 AU", Format::Rgb8A2Au as usize),
    ("enum|Format|RGB8 A2 PU", Format::Rgb8A2Pu as usize),
    ("enum|Format|RGB32F RTZ", Format::Rgb32FRtz as usize),
    ("enum|Format|RGBA32F RTZ", Format::Rgba32FRtz as usize),
    ("enum|RGB Component Order|RGBA", RgbComponentOrder::Rgba as usize),
    ("enum|RGB Component Order|GRBA", RgbComponentOrder::Grba as usize),
    ("enum|RGB Component Order|BGRA", RgbComponentOrder::Bgra as usize),
    ("enum|RGB Component Order|ARGB", RgbComponentOrder::Argb as usize),
    ("enum|RGB Component Order|AGRB", RgbComponentOrder::Agrb as usize),
    ("enum|RGB Component Order|ABGR", RgbComponentOrder::Abgr as usize),
    ("enum|RGB Component Order|RGB1", RgbComponentOrder::Rgb1 as usize),
    ("enum|RGB Component Order|GRB1", RgbComponentOrder::Grb1 as usize),
    ("enum|RGB Component Order|BGR1", RgbComponentOrder::Bgr1 as usize),
    ("enum|RGB Component Order|1RGB", RgbComponentOrder::_1Rgb as usize),
    ("enum|RGB Component Order|1GRB", RgbComponentOrder::_1Grb as usize),
    ("enum|RGB Component Order|1BGR", RgbComponentOrder::_1Bgr as usize),
    ("enum|RGB Component Order|RRRR", RgbComponentOrder::Rrrr as usize),
    ("enum|RGB Component Order|RRR1", RgbComponentOrder::Rrr1 as usize),
    ("enum|RGB Component Order|RRRA", RgbComponentOrder::Rrra as usize),
    ("enum|RGB Component Order|000A", RgbComponentOrder::_000A as usize),
    ("enum|RGB Component Order|0001", RgbComponentOrder::_0001 as usize),
    ("enum|RGB Component Order|0000", RgbComponentOrder::_0000 as usize),
    ("enum|RGB Component Order|Snap4 v9", RgbComponentOrder::Snap4V9 as usize),
    ("enum|RGB Component Order|Snap4 v10", RgbComponentOrder::Snap4V10 as usize),
    ("enum|RGB Component Order|Snap4 v11", RgbComponentOrder::Snap4V11 as usize),
    ("enum|RGB Component Order|Snap4 v12", RgbComponentOrder::Snap4V12 as usize),
    ("enum|RGB Component Order|Snap4 v13", RgbComponentOrder::Snap4V13 as usize),
    ("enum|RGB Component Order|Snap4 v14", RgbComponentOrder::Snap4V14 as usize),
    ("enum|RGB Component Order|Snap4 v15", RgbComponentOrder::Snap4V15 as usize),
    ("enum|RGB Component Order|Snap4 v16", RgbComponentOrder::Snap4V16 as usize),
    ("enum|RGB Component Order|R000", RgbComponentOrder::R000 as usize),
    ("enum|RGB Component Order|RBGA", RgbComponentOrder::Rbga as usize),
    ("enum|YUV Swizzle|YUVA", YuvSwizzle::Yuva as usize),
    ("enum|YUV Swizzle|YVUA", YuvSwizzle::Yvua as usize),
    ("enum|YUV Swizzle|UYVA", YuvSwizzle::Uyva as usize),
    ("enum|YUV Swizzle|UVYA", YuvSwizzle::Uvya as usize),
    ("enum|YUV Swizzle|VUYA", YuvSwizzle::Vuya as usize),
    ("enum|YUV Swizzle|VYUA", YuvSwizzle::Vyua as usize),
    ("enum|YUV Swizzle|Y00A", YuvSwizzle::Y00A as usize),
    ("enum|YUV Swizzle|YXXA", YuvSwizzle::Yxxa as usize),
    ("enum|YUV Conversion Mode|No Conversion", YuvConversionMode::NoConversion as usize),
    ("enum|YUV Conversion Mode|BT 601", YuvConversionMode::Bt601 as usize),
    ("enum|YUV Conversion Mode|BT 709", YuvConversionMode::Bt709 as usize),
    ("enum|YUV Conversion Mode|BT 2020", YuvConversionMode::Bt2020 as usize),
    ("enum|YUV Cr Siting|Co-Sited", YuvCrSiting::CoSited as usize),
    ("enum|YUV Cr Siting|Center Y", YuvCrSiting::CenterY as usize),
    ("enum|YUV Cr Siting|Center X", YuvCrSiting::CenterX as usize),
    ("enum|YUV Cr Siting|Center", YuvCrSiting::Center as usize),
    ("enum|YUV Cr Siting|One Quarter", YuvCrSiting::OneQuarter as usize),
    ("enum|YUV Cr Siting|Three Quarters", YuvCrSiting::ThreeQuarters as usize),
    ("enum|YUV Cr Siting|Replicated", YuvCrSiting::Replicated as usize),
    ("enum|ASTC 2D Dimension|4", Astc2DDimension::_4 as usize),
    ("enum|ASTC 2D Dimension|5", Astc2DDimension::_5 as usize),
    ("enum|ASTC 2D Dimension|6", Astc2DDimension::_6 as usize),
    ("enum|ASTC 2D Dimension|8", Astc2DDimension::_8 as usize),
    ("enum|ASTC 2D Dimension|10", Astc2DDimension::_10 as usize),
    ("enum|ASTC 2D Dimension|12", Astc2DDimension::_12 as usize),
    ("enum|ASTC 3D Dimension|4", Astc3DDimension::_4 as usize),
    ("enum|ASTC 3D Dimension|5", Astc3DDimension::_5 as usize),
    ("enum|ASTC 3D Dimension|6", Astc3DDimension::_6 as usize),
    ("enum|ASTC 3D Dimension|3", Astc3DDimension::_3 as usize),
    ("enum|Pixel Kill|Force Early", PixelKill::ForceEarly as usize),
    ("enum|Pixel Kill|Strong Early", PixelKill::StrongEarly as usize),
    ("enum|Pixel Kill|Weak Early", PixelKill::WeakEarly as usize),
    ("enum|Pixel Kill|Force Late", PixelKill::ForceLate as usize),
    ("enum|Block Format|No Write", BlockFormat::NoWrite as usize),
    ("enum|Block Format|Tiled U-Interleaved", BlockFormat::TiledUInterleaved as usize),
    ("enum|Block Format|Linear", BlockFormat::Linear as usize),
    ("enum|Block Format|AFBC", BlockFormat::Afbc as usize),
    ("enum|Block Format|AFBC Tiled", BlockFormat::AfbcTiled as usize),
    ("enum|Mipmap Mode|Nearest", MipmapMode::Nearest as usize),
    ("enum|Mipmap Mode|None", MipmapMode::None as usize),
    ("enum|Mipmap Mode|Performance Trilinear", MipmapMode::PerformanceTrilinear as usize),
    ("enum|Mipmap Mode|Trilinear", MipmapMode::Trilinear as usize),
    ("enum|LOD Algorithm|Isotropic", LodAlgorithm::Isotropic as usize),
    ("enum|LOD Algorithm|Anisotropic", LodAlgorithm::Anisotropic as usize),
    ("enum|MSAA|Single", Msaa::Single as usize),
    ("enum|MSAA|Average", Msaa::Average as usize),
    ("enum|MSAA|Multiple", Msaa::Multiple as usize),
    ("enum|MSAA|Layered", Msaa::Layered as usize),
    ("enum|Index Type|None", IndexType::None as usize),
    ("enum|Index Type|UINT8", IndexType::Uint8 as usize),
    ("enum|Index Type|UINT16", IndexType::Uint16 as usize),
    ("enum|Index Type|UINT32", IndexType::Uint32 as usize),
    ("enum|Occlusion Mode|Disabled", OcclusionMode::Disabled as usize),
    ("enum|Occlusion Mode|Predicate", OcclusionMode::Predicate as usize),
    ("enum|Occlusion Mode|Counter", OcclusionMode::Counter as usize),
    ("enum|Stencil Op|Keep", StencilOp::Keep as usize),
    ("enum|Stencil Op|Replace", StencilOp::Replace as usize),
    ("enum|Stencil Op|Zero", StencilOp::Zero as usize),
    ("enum|Stencil Op|Invert", StencilOp::Invert as usize),
    ("enum|Stencil Op|Incr Wrap", StencilOp::IncrWrap as usize),
    ("enum|Stencil Op|Decr Wrap", StencilOp::DecrWrap as usize),
    ("enum|Stencil Op|Incr Sat", StencilOp::IncrSat as usize),
    ("enum|Stencil Op|Decr Sat", StencilOp::DecrSat as usize),
    ("enum|Texture Dimension|Cube", TextureDimension::Cube as usize),
    ("enum|Texture Dimension|1D", TextureDimension::_1D as usize),
    ("enum|Texture Dimension|2D", TextureDimension::_2D as usize),
    ("enum|Texture Dimension|3D", TextureDimension::_3D as usize),
    ("enum|Texture Layout|Tiled", TextureLayout::Tiled as usize),
    ("enum|Texture Layout|Linear", TextureLayout::Linear as usize),
    ("enum|Texture Layout|AFBC", TextureLayout::Afbc as usize),
    ("enum|AFBC Surface Flag|YTR", AfbcSurfaceFlag::Ytr as usize),
    ("enum|AFBC Surface Flag|Split Block", AfbcSurfaceFlag::SplitBlock as usize),
    ("enum|AFBC Surface Flag|Wide Block", AfbcSurfaceFlag::WideBlock as usize),
    ("enum|AFBC Surface Flag|Tiled Header", AfbcSurfaceFlag::TiledHeader as usize),
    ("enum|AFBC Surface Flag|Prefetch", AfbcSurfaceFlag::Prefetch as usize),
    ("enum|AFBC Surface Flag|Check Payload Range", AfbcSurfaceFlag::CheckPayloadRange as usize),
    ("enum|Wrap Mode|Repeat", WrapMode::Repeat as usize),
    ("enum|Wrap Mode|Clamp to Edge", WrapMode::ClampToEdge as usize),
    ("enum|Wrap Mode|Clamp to Border", WrapMode::ClampToBorder as usize),
    ("enum|Wrap Mode|Mirrored Repeat", WrapMode::MirroredRepeat as usize),
    ("enum|Wrap Mode|Mirrored Clamp to Edge", WrapMode::MirroredClampToEdge as usize),
    ("enum|Wrap Mode|Mirrored Clamp to Border", WrapMode::MirroredClampToBorder as usize),
    ("enum|Blend Operand A|Zero", BlendOperandA::Zero as usize),
    ("enum|Blend Operand A|Src", BlendOperandA::Src as usize),
    ("enum|Blend Operand A|Dest", BlendOperandA::Dest as usize),
    ("enum|Blend Operand B|Src Minus Dest", BlendOperandB::SrcMinusDest as usize),
    ("enum|Blend Operand B|Src Plus Dest", BlendOperandB::SrcPlusDest as usize),
    ("enum|Blend Operand B|Src", BlendOperandB::Src as usize),
    ("enum|Blend Operand B|Dest", BlendOperandB::Dest as usize),
    ("enum|Blend Operand C|Zero", BlendOperandC::Zero as usize),
    ("enum|Blend Operand C|Src", BlendOperandC::Src as usize),
    ("enum|Blend Operand C|Dest", BlendOperandC::Dest as usize),
    ("enum|Blend Operand C|Src x 2", BlendOperandC::SrcX2 as usize),
    ("enum|Blend Operand C|Src Alpha", BlendOperandC::SrcAlpha as usize),
    ("enum|Blend Operand C|Dest Alpha", BlendOperandC::DestAlpha as usize),
    ("enum|Blend Operand C|Constant", BlendOperandC::Constant as usize),
    ("enum|Register File Format|F16", RegisterFileFormat::F16 as usize),
    ("enum|Register File Format|F32", RegisterFileFormat::F32 as usize),
    ("enum|Register File Format|I32", RegisterFileFormat::I32 as usize),
    ("enum|Register File Format|U32", RegisterFileFormat::U32 as usize),
    ("enum|Register File Format|I16", RegisterFileFormat::I16 as usize),
    ("enum|Register File Format|U16", RegisterFileFormat::U16 as usize),
    ("enum|Message Type|Disabled", MessageType::Disabled as usize),
    ("enum|Message Type|LD_VAR", MessageType::LdVar as usize),
    ("enum|Message Type|VAR_TEX", MessageType::VarTex as usize),
    ("enum|Message Preload Register Format|F32", MessagePreloadRegisterFormat::F32 as usize),
    ("enum|Message Preload Register Format|F16", MessagePreloadRegisterFormat::F16 as usize),
    ("enum|Blend Mode|Shader", BlendMode::Shader as usize),
    ("enum|Blend Mode|Opaque", BlendMode::Opaque as usize),
    ("enum|Blend Mode|Fixed-Function", BlendMode::FixedFunction as usize),
    ("enum|Blend Mode|Off", BlendMode::Off as usize),
    ("enum|Point Size Array Format|None", PointSizeArrayFormat::None as usize),
    ("enum|Point Size Array Format|FP16", PointSizeArrayFormat::Fp16 as usize),
    ("enum|Point Size Array Format|FP32", PointSizeArrayFormat::Fp32 as usize),
    ("enum|Primitive Restart|None", PrimitiveRestart::None as usize),
    ("enum|Primitive Restart|Implicit", PrimitiveRestart::Implicit as usize),
    ("enum|Primitive Restart|Explicit", PrimitiveRestart::Explicit as usize),
    (
        "enum|Shader Register Allocation|64 Per Thread",
        ShaderRegisterAllocation::_64PerThread as usize,
    ),
    (
        "enum|Shader Register Allocation|32 Per Thread",
        ShaderRegisterAllocation::_32PerThread as usize,
    ),
    ("enum|Warp Limit|None", WarpLimit::None as usize),
    ("enum|Warp Limit|2", WarpLimit::_2 as usize),
    ("enum|Warp Limit|4", WarpLimit::_4 as usize),
    ("enum|Warp Limit|8", WarpLimit::_8 as usize),
    ("enum|Color Buffer Internal Format|Raw Value", ColorBufferInternalFormat::RawValue as usize),
    ("enum|Color Buffer Internal Format|R8G8B8A8", ColorBufferInternalFormat::R8G8B8A8 as usize),
    (
        "enum|Color Buffer Internal Format|R10G10B10A2",
        ColorBufferInternalFormat::R10G10B10A2 as usize,
    ),
    ("enum|Color Buffer Internal Format|R8G8B8A2", ColorBufferInternalFormat::R8G8B8A2 as usize),
    ("enum|Color Buffer Internal Format|R4G4B4A4", ColorBufferInternalFormat::R4G4B4A4 as usize),
    ("enum|Color Buffer Internal Format|R5G6B5A0", ColorBufferInternalFormat::R5G6B5A0 as usize),
    ("enum|Color Buffer Internal Format|R5G5B5A1", ColorBufferInternalFormat::R5G5B5A1 as usize),
    ("enum|Color Buffer Internal Format|RAW8", ColorBufferInternalFormat::Raw8 as usize),
    ("enum|Color Buffer Internal Format|RAW16", ColorBufferInternalFormat::Raw16 as usize),
    ("enum|Color Buffer Internal Format|RAW32", ColorBufferInternalFormat::Raw32 as usize),
    ("enum|Color Buffer Internal Format|RAW64", ColorBufferInternalFormat::Raw64 as usize),
    ("enum|Color Buffer Internal Format|RAW128", ColorBufferInternalFormat::Raw128 as usize),
    ("enum|Color Format|RAW8", ColorFormat::Raw8 as usize),
    ("enum|Color Format|RAW16", ColorFormat::Raw16 as usize),
    ("enum|Color Format|RAW24", ColorFormat::Raw24 as usize),
    ("enum|Color Format|RAW32", ColorFormat::Raw32 as usize),
    ("enum|Color Format|RAW48", ColorFormat::Raw48 as usize),
    ("enum|Color Format|RAW64", ColorFormat::Raw64 as usize),
    ("enum|Color Format|RAW96", ColorFormat::Raw96 as usize),
    ("enum|Color Format|RAW128", ColorFormat::Raw128 as usize),
    ("enum|Color Format|RAW192", ColorFormat::Raw192 as usize),
    ("enum|Color Format|RAW256", ColorFormat::Raw256 as usize),
    ("enum|Color Format|RAW384", ColorFormat::Raw384 as usize),
    ("enum|Color Format|RAW512", ColorFormat::Raw512 as usize),
    ("enum|Color Format|RAW768", ColorFormat::Raw768 as usize),
    ("enum|Color Format|RAW1024", ColorFormat::Raw1024 as usize),
    ("enum|Color Format|RAW1536", ColorFormat::Raw1536 as usize),
    ("enum|Color Format|RAW2048", ColorFormat::Raw2048 as usize),
    ("enum|Color Format|R8", ColorFormat::R8 as usize),
    ("enum|Color Format|R8G8", ColorFormat::R8G8 as usize),
    ("enum|Color Format|R8G8B8", ColorFormat::R8G8B8 as usize),
    ("enum|Color Format|R8G8B8A8", ColorFormat::R8G8B8A8 as usize),
    ("enum|Color Format|R4G4B4A4", ColorFormat::R4G4B4A4 as usize),
    ("enum|Color Format|R5G6B5", ColorFormat::R5G6B5 as usize),
    ("enum|Color Format|R8G8B8_FROM_R8G8B8A2", ColorFormat::R8G8B8FromR8G8B8A2 as usize),
    ("enum|Color Format|R10G10B10A2", ColorFormat::R10G10B10A2 as usize),
    ("enum|Color Format|A2B10G10R10", ColorFormat::A2B10G10R10 as usize),
    ("enum|Color Format|R5G5B5A1", ColorFormat::R5G5B5A1 as usize),
    ("enum|Color Format|A1B5G5R5", ColorFormat::A1B5G5R5 as usize),
    ("enum|Color Format|NATIVE", ColorFormat::Native as usize),
    (
        "enum|Downsampling Accumulation Mode|Unsigned normalized integer",
        DownsamplingAccumulationMode::UnsignedNormalizedInteger as usize,
    ),
    (
        "enum|Downsampling Accumulation Mode|Signed normalized integer",
        DownsamplingAccumulationMode::SignedNormalizedInteger as usize,
    ),
    ("enum|Sample Layout|Ordered 4x Grid", SampleLayout::Ordered4XGrid as usize),
    ("enum|Sample Layout|Rotated 4x Grid", SampleLayout::Rotated4XGrid as usize),
    ("enum|Sample Layout|D3D 8x Grid", SampleLayout::D3D8XGrid as usize),
    ("enum|Sample Layout|D3D 16x Grid", SampleLayout::D3D16XGrid as usize),
    ("enum|ZS Format|D16", ZsFormat::D16 as usize),
    ("enum|ZS Format|D24", ZsFormat::D24 as usize),
    ("enum|ZS Format|D24X8", ZsFormat::D24X8 as usize),
    ("enum|ZS Format|D24S8", ZsFormat::D24S8 as usize),
    ("enum|ZS Format|X8D24", ZsFormat::X8D24 as usize),
    ("enum|ZS Format|S8D24", ZsFormat::S8D24 as usize),
    ("enum|ZS Format|D32_X8X24", ZsFormat::D32X8X24 as usize),
    ("enum|ZS Format|D32", ZsFormat::D32 as usize),
    ("enum|ZS Format|D32_S8X24", ZsFormat::D32S8X24 as usize),
    ("enum|ZS Preload Format|D32_S8X24", ZsPreloadFormat::D32S8X24 as usize),
    ("enum|S Format|S8", SFormat::S8 as usize),
    ("enum|S Format|S8X8", SFormat::S8X8 as usize),
    ("enum|S Format|S8X24", SFormat::S8X24 as usize),
    ("enum|S Format|X24S8", SFormat::X24S8 as usize),
    ("enum|S Format|X8S8", SFormat::X8S8 as usize),
    ("enum|S Format|X32_S8X24", SFormat::X32S8X24 as usize),
    ("enum|Tie-Break Rule|0_IN_180_OUT", TieBreakRule::_0In180Out as usize),
    ("enum|Tie-Break Rule|0_OUT_180_IN", TieBreakRule::_0Out180In as usize),
    ("enum|Tie-Break Rule|MINUS_180_IN_0_OUT", TieBreakRule::Minus180In0Out as usize),
    ("enum|Tie-Break Rule|MINUS_180_OUT_0_IN", TieBreakRule::Minus180Out0In as usize),
    ("enum|Tie-Break Rule|90_IN_270_OUT", TieBreakRule::_90In270Out as usize),
    ("enum|Tie-Break Rule|90_OUT_270_IN", TieBreakRule::_90Out270In as usize),
    ("enum|Tie-Break Rule|MINUS_90_IN_90_OUT", TieBreakRule::Minus90In90Out as usize),
    ("enum|Tie-Break Rule|MINUS_90_OUT_90_IN", TieBreakRule::Minus90Out90In as usize),
    ("enum|Sample Pattern|Single-sampled", SamplePattern::SingleSampled as usize),
    ("enum|Sample Pattern|Ordered 4x Grid", SamplePattern::Ordered4XGrid as usize),
    ("enum|Sample Pattern|Rotated 4x Grid", SamplePattern::Rotated4XGrid as usize),
    ("enum|Sample Pattern|D3D 8x Grid", SamplePattern::D3D8XGrid as usize),
    ("enum|Sample Pattern|D3D 16x Grid", SamplePattern::D3D16XGrid as usize),
    ("enum|Z Internal Format|D16", ZInternalFormat::D16 as usize),
    ("enum|Z Internal Format|D24", ZInternalFormat::D24 as usize),
    ("enum|Z Internal Format|D32", ZInternalFormat::D32 as usize),
    ("enum|Pre Post Frame Shader Mode|Never", PrePostFrameShaderMode::Never as usize),
    ("enum|Pre Post Frame Shader Mode|Always", PrePostFrameShaderMode::Always as usize),
    ("enum|Pre Post Frame Shader Mode|Intersect", PrePostFrameShaderMode::Intersect as usize),
    (
        "enum|Pre Post Frame Shader Mode|Early ZS always",
        PrePostFrameShaderMode::EarlyZsAlways as usize,
    ),
    ("enum|YUV Conv K6|0", YuvConvK6::_0 as usize),
    ("enum|YUV Conv K6|16", YuvConvK6::_16 as usize),
    ("enum|YUV Conv K7 Clamp|MINUS_128_TO_127", YuvConvK7Clamp::Minus128To127 as usize),
    ("enum|YUV Conv K7 Clamp|MINUS_112_TO_111", YuvConvK7Clamp::Minus112To111 as usize),
    ("enum|YUV Conv K7 Clamp|0_TO_255", YuvConvK7Clamp::_0To255 as usize),
    ("enum|YUV Conv K7 Clamp|16_TO_239", YuvConvK7Clamp::_16To239 as usize),
    ("enum|YUV Conv K8|220", YuvConvK8::_220 as usize),
    ("enum|YUV Conv K8|256", YuvConvK8::_256 as usize),
    ("enum|Write Value Type|Cycle Counter", WriteValueType::CycleCounter as usize),
    ("enum|Write Value Type|System Timestamp", WriteValueType::SystemTimestamp as usize),
    ("enum|Write Value Type|Zero", WriteValueType::Zero as usize),
    ("enum|Write Value Type|Immediate 8", WriteValueType::Immediate8 as usize),
    ("enum|Write Value Type|Immediate 16", WriteValueType::Immediate16 as usize),
    ("enum|Write Value Type|Immediate 32", WriteValueType::Immediate32 as usize),
    ("enum|Write Value Type|Immediate 64", WriteValueType::Immediate64 as usize),
];

pub fn read_attribute_type(raw: &mut Raw) -> AttributeType {
    raw.choose(
        &[
            AttributeType::_1D,
            AttributeType::_1DPotDivisor,
            AttributeType::_1DModulus,
            AttributeType::_1DNpotDivisor,
            AttributeType::_3DLinear,
            AttributeType::_3DInterleaved,
            AttributeType::_1DPrimitiveIndexBuffer,
            AttributeType::_1DPotDivisorWriteReduction,
            AttributeType::_1DModulusWriteReduction,
            AttributeType::_1DNpotDivisorWriteReduction,
            AttributeType::Continuation,
        ],
        |value| value as u32,
    )
}

pub fn read_channel(raw: &mut Raw) -> Channel {
    raw.choose(
        &[Channel::R, Channel::G, Channel::B, Channel::A, Channel::_0, Channel::_1],
        |value| value as u32,
    )
}

pub fn read_depth_source(raw: &mut Raw) -> DepthSource {
    raw.choose(
        &[
            DepthSource::Minimum,
            DepthSource::Maximum,
            DepthSource::FixedFunction,
            DepthSource::Shader,
        ],
        |value| value as u32,
    )
}

pub fn read_job_type(raw: &mut Raw) -> JobType {
    raw.choose(
        &[
            JobType::NotStarted,
            JobType::Null,
            JobType::WriteValue,
            JobType::CacheFlush,
            JobType::Compute,
            JobType::Vertex,
            JobType::Geometry,
            JobType::Tiler,
            JobType::Fused,
            JobType::Fragment,
            JobType::IndexedVertex,
        ],
        |value| value as u32,
    )
}

pub fn read_draw_mode(raw: &mut Raw) -> DrawMode {
    raw.choose(
        &[
            DrawMode::None,
            DrawMode::Points,
            DrawMode::Lines,
            DrawMode::LineStrip,
            DrawMode::LineLoop,
            DrawMode::Triangles,
            DrawMode::TriangleStrip,
            DrawMode::TriangleFan,
            DrawMode::Polygon,
            DrawMode::Quads,
        ],
        |value| value as u32,
    )
}

pub fn read_func(raw: &mut Raw) -> Func {
    raw.choose(
        &[
            Func::Never,
            Func::Less,
            Func::Equal,
            Func::Lequal,
            Func::Greater,
            Func::NotEqual,
            Func::Gequal,
            Func::Always,
        ],
        |value| value as u32,
    )
}

#[expect(clippy::too_many_lines, reason = "a table, with a line for each entry")]
pub fn read_format(raw: &mut Raw) -> Format {
    raw.choose(
        &[
            Format::Etc2Rgb8,
            Format::Etc2R11Unorm,
            Format::Etc2Rgba8,
            Format::Etc2Rg11Unorm,
            Format::R4A4Unorm,
            Format::A4R4Unorm,
            Format::Bc1Unorm,
            Format::Bc2Unorm,
            Format::Bc3Unorm,
            Format::Bc4Unorm,
            Format::Bc4Snorm,
            Format::Bc5Unorm,
            Format::Bc5Snorm,
            Format::Bc6HUf16,
            Format::Bc6HSf16,
            Format::Bc7Unorm,
            Format::Etc2R11Snorm,
            Format::Etc2Rg11Snorm,
            Format::Etc2Rgb8A1,
            Format::Astc3DLdr,
            Format::Astc3DHdr,
            Format::Astc2DLdr,
            Format::Astc2DHdr,
            Format::R8A8Unorm,
            Format::A8R8Unorm,
            Format::A8Unorm,
            Format::Raw10,
            Format::Raw12,
            Format::R8G8B8G8,
            Format::G8R8G8B8,
            Format::Yuv8,
            Format::Yuva8,
            Format::Yuyv8,
            Format::Vyuy8,
            Format::Y8Uv8_422,
            Format::Y8U8V8_422,
            Format::Y8Uv8_420,
            Format::Y8U8V8_420,
            Format::Yuv10A2,
            Format::A2Yuv10,
            Format::Yuyaayvyaa,
            Format::Yuyv10,
            Format::Vyuy10,
            Format::Y10Uv10_422,
            Format::Y10Uv10_420,
            Format::Yuv16,
            Format::Yuva16,
            Format::Yuyv16,
            Format::Vyuy16,
            Format::Y10X6U10X6V10X6_422,
            Format::Y16Uv16_422,
            Format::Y10X6U10X6V10X6_420,
            Format::Y16Uv16_420,
            Format::Y8Uv8Bl422,
            Format::Y8Uv8Bl420,
            Format::CustomYuv2,
            Format::CustomYuv3,
            Format::CustomYuv4,
            Format::CustomYuv5,
            Format::Astc2DNarrow,
            Format::Astc3DNarrow,
            Format::Rgb565,
            Format::Rgb5A1Unorm,
            Format::A1Bgr5Unorm,
            Format::Rgb10A2Unorm,
            Format::A2Bgr10Unorm,
            Format::Rgb10A2Snorm,
            Format::A2Bgr10Snorm,
            Format::Rgb10A2Ui,
            Format::A2Bgr10Ui,
            Format::Rgb10A2I,
            Format::A2Bgr10I,
            Format::Z16Unorm,
            Format::Z32,
            Format::Z24X8Unorm,
            Format::X8Z24,
            Format::X32S8X24,
            Format::X24S8X32,
            Format::R32Fixed,
            Format::Rg32Fixed,
            Format::Rgb32Fixed,
            Format::Rgba32Fixed,
            Format::X24S8,
            Format::S8X24,
            Format::Z32X32,
            Format::X32Z32,
            Format::R11FG11FB10F,
            Format::B10FG11FR11F,
            Format::R9FG9FB9FE5F,
            Format::E5FB9FG9FR9F,
            Format::S8,
            Format::Snap4,
            Format::Constant,
            Format::R8Snorm,
            Format::R16Snorm,
            Format::R32Snorm,
            Format::Rg4Snorm,
            Format::Rg8Snorm,
            Format::Rg16Snorm,
            Format::Rg32Snorm,
            Format::Rgb8Snorm,
            Format::Rgb16Snorm,
            Format::Rgb32Snorm,
            Format::Rgba2Snorm,
            Format::Rgba4Snorm,
            Format::Rgba8Snorm,
            Format::Rgba16Snorm,
            Format::Rgba32Snorm,
            Format::R8Ui,
            Format::R16Ui,
            Format::R32Ui,
            Format::Rg4Ui,
            Format::Rg8Ui,
            Format::Rg16Ui,
            Format::Rg32Ui,
            Format::Rgb8Ui,
            Format::Rgb16Ui,
            Format::Rgb32Ui,
            Format::Rgba2Ui,
            Format::Rgba4Ui,
            Format::Rgba8Ui,
            Format::Rgba16Ui,
            Format::Rgba32Ui,
            Format::R8Unorm,
            Format::R16Unorm,
            Format::R32Unorm,
            Format::R32F,
            Format::Rg4Unorm,
            Format::Rg8Unorm,
            Format::Rg16Unorm,
            Format::Rg32Unorm,
            Format::Rg32F,
            Format::Rgb8Unorm,
            Format::Rgb16Unorm,
            Format::Rgb32Unorm,
            Format::Rgb32F,
            Format::Rgba2Unorm,
            Format::Rgba4Unorm,
            Format::Rgba8Unorm,
            Format::Rgba16Unorm,
            Format::Rgba32Unorm,
            Format::Rgba32F,
            Format::R8I,
            Format::R16I,
            Format::R32I,
            Format::R16F,
            Format::Rg4I,
            Format::Rg8I,
            Format::Rg16I,
            Format::Rg32I,
            Format::Rg16F,
            Format::Rgb8I,
            Format::Rgb16I,
            Format::Rgb32I,
            Format::Rgb16F,
            Format::Rgba2I,
            Format::Rgba4I,
            Format::Rgba8I,
            Format::Rgba16I,
            Format::Rgba32I,
            Format::Rgba16F,
            Format::Rgb5A1Au,
            Format::Rgb5A1Pu,
            Format::R5G6B5Au,
            Format::R5G6B5Pu,
            Format::Snap4V,
            Format::R32FRtz,
            Format::Rgba4Au,
            Format::Rgba4Pu,
            Format::Rgba8Tb,
            Format::Rgb10A2Tb,
            Format::Rg32FRtz,
            Format::TessVertexPack,
            Format::Rgb8A2Au,
            Format::Rgb8A2Pu,
            Format::Rgb32FRtz,
            Format::Rgba32FRtz,
        ],
        |value| value as u32,
    )
}

pub fn read_rgb_component_order(raw: &mut Raw) -> RgbComponentOrder {
    raw.choose(
        &[
            RgbComponentOrder::Rgba,
            RgbComponentOrder::Grba,
            RgbComponentOrder::Bgra,
            RgbComponentOrder::Argb,
            RgbComponentOrder::Agrb,
            RgbComponentOrder::Abgr,
            RgbComponentOrder::Rgb1,
            RgbComponentOrder::Grb1,
            RgbComponentOrder::Bgr1,
            RgbComponentOrder::_1Rgb,
            RgbComponentOrder::_1Grb,
            RgbComponentOrder::_1Bgr,
            RgbComponentOrder::Rrrr,
            RgbComponentOrder::Rrr1,
            RgbComponentOrder::Rrra,
            RgbComponentOrder::_000A,
            RgbComponentOrder::_0001,
            RgbComponentOrder::_0000,
            RgbComponentOrder::Snap4V9,
            RgbComponentOrder::Snap4V10,
            RgbComponentOrder::Snap4V11,
            RgbComponentOrder::Snap4V12,
            RgbComponentOrder::Snap4V13,
            RgbComponentOrder::Snap4V14,
            RgbComponentOrder::Snap4V15,
            RgbComponentOrder::Snap4V16,
            RgbComponentOrder::R000,
            RgbComponentOrder::Rbga,
        ],
        |value| value as u32,
    )
}

pub fn read_yuv_swizzle(raw: &mut Raw) -> YuvSwizzle {
    raw.choose(
        &[
            YuvSwizzle::Yuva,
            YuvSwizzle::Yvua,
            YuvSwizzle::Uyva,
            YuvSwizzle::Uvya,
            YuvSwizzle::Vuya,
            YuvSwizzle::Vyua,
            YuvSwizzle::Y00A,
            YuvSwizzle::Yxxa,
        ],
        |value| value as u32,
    )
}

pub fn read_yuv_conversion_mode(raw: &mut Raw) -> YuvConversionMode {
    raw.choose(
        &[
            YuvConversionMode::NoConversion,
            YuvConversionMode::Bt601,
            YuvConversionMode::Bt709,
            YuvConversionMode::Bt2020,
        ],
        |value| value as u32,
    )
}

pub fn read_yuv_cr_siting(raw: &mut Raw) -> YuvCrSiting {
    raw.choose(
        &[
            YuvCrSiting::CoSited,
            YuvCrSiting::CenterY,
            YuvCrSiting::CenterX,
            YuvCrSiting::Center,
            YuvCrSiting::OneQuarter,
            YuvCrSiting::ThreeQuarters,
            YuvCrSiting::Replicated,
        ],
        |value| value as u32,
    )
}

pub fn read_pixel_kill(raw: &mut Raw) -> PixelKill {
    raw.choose(
        &[
            PixelKill::ForceEarly,
            PixelKill::StrongEarly,
            PixelKill::WeakEarly,
            PixelKill::ForceLate,
        ],
        |value| value as u32,
    )
}

pub fn read_block_format(raw: &mut Raw) -> BlockFormat {
    raw.choose(
        &[
            BlockFormat::NoWrite,
            BlockFormat::TiledUInterleaved,
            BlockFormat::Linear,
            BlockFormat::Afbc,
            BlockFormat::AfbcTiled,
        ],
        |value| value as u32,
    )
}

pub fn read_mipmap_mode(raw: &mut Raw) -> MipmapMode {
    raw.choose(
        &[
            MipmapMode::Nearest,
            MipmapMode::None,
            MipmapMode::PerformanceTrilinear,
            MipmapMode::Trilinear,
        ],
        |value| value as u32,
    )
}

pub fn read_lod_algorithm(raw: &mut Raw) -> LodAlgorithm {
    raw.choose(&[LodAlgorithm::Isotropic, LodAlgorithm::Anisotropic], |value| value as u32)
}

pub fn read_msaa(raw: &mut Raw) -> Msaa {
    raw.choose(&[Msaa::Single, Msaa::Average, Msaa::Multiple, Msaa::Layered], |value| value as u32)
}

pub fn read_index_type(raw: &mut Raw) -> IndexType {
    raw.choose(
        &[IndexType::None, IndexType::Uint8, IndexType::Uint16, IndexType::Uint32],
        |value| value as u32,
    )
}

pub fn read_occlusion_mode(raw: &mut Raw) -> OcclusionMode {
    raw.choose(
        &[OcclusionMode::Disabled, OcclusionMode::Predicate, OcclusionMode::Counter],
        |value| value as u32,
    )
}

pub fn read_stencil_op(raw: &mut Raw) -> StencilOp {
    raw.choose(
        &[
            StencilOp::Keep,
            StencilOp::Replace,
            StencilOp::Zero,
            StencilOp::Invert,
            StencilOp::IncrWrap,
            StencilOp::DecrWrap,
            StencilOp::IncrSat,
            StencilOp::DecrSat,
        ],
        |value| value as u32,
    )
}

pub fn read_texture_dimension(raw: &mut Raw) -> TextureDimension {
    raw.choose(
        &[
            TextureDimension::Cube,
            TextureDimension::_1D,
            TextureDimension::_2D,
            TextureDimension::_3D,
        ],
        |value| value as u32,
    )
}

pub fn read_texture_layout(raw: &mut Raw) -> TextureLayout {
    raw.choose(&[TextureLayout::Tiled, TextureLayout::Linear, TextureLayout::Afbc], |value| {
        value as u32
    })
}

pub fn read_wrap_mode(raw: &mut Raw) -> WrapMode {
    raw.choose(
        &[
            WrapMode::Repeat,
            WrapMode::ClampToEdge,
            WrapMode::ClampToBorder,
            WrapMode::MirroredRepeat,
            WrapMode::MirroredClampToEdge,
            WrapMode::MirroredClampToBorder,
        ],
        |value| value as u32,
    )
}

pub fn read_blend_operand_a(raw: &mut Raw) -> BlendOperandA {
    raw.choose(&[BlendOperandA::Zero, BlendOperandA::Src, BlendOperandA::Dest], |value| {
        value as u32
    })
}

pub fn read_blend_operand_b(raw: &mut Raw) -> BlendOperandB {
    raw.choose(
        &[
            BlendOperandB::SrcMinusDest,
            BlendOperandB::SrcPlusDest,
            BlendOperandB::Src,
            BlendOperandB::Dest,
        ],
        |value| value as u32,
    )
}

pub fn read_blend_operand_c(raw: &mut Raw) -> BlendOperandC {
    raw.choose(
        &[
            BlendOperandC::Zero,
            BlendOperandC::Src,
            BlendOperandC::Dest,
            BlendOperandC::SrcX2,
            BlendOperandC::SrcAlpha,
            BlendOperandC::DestAlpha,
            BlendOperandC::Constant,
        ],
        |value| value as u32,
    )
}

pub fn read_register_file_format(raw: &mut Raw) -> RegisterFileFormat {
    raw.choose(
        &[
            RegisterFileFormat::F16,
            RegisterFileFormat::F32,
            RegisterFileFormat::I32,
            RegisterFileFormat::U32,
            RegisterFileFormat::I16,
            RegisterFileFormat::U16,
        ],
        |value| value as u32,
    )
}

pub fn read_message_preload_register_format(raw: &mut Raw) -> MessagePreloadRegisterFormat {
    raw.choose(&[MessagePreloadRegisterFormat::F32, MessagePreloadRegisterFormat::F16], |value| {
        value as u32
    })
}

pub fn read_point_size_array_format(raw: &mut Raw) -> PointSizeArrayFormat {
    raw.choose(
        &[PointSizeArrayFormat::None, PointSizeArrayFormat::Fp16, PointSizeArrayFormat::Fp32],
        |value| value as u32,
    )
}

pub fn read_primitive_restart(raw: &mut Raw) -> PrimitiveRestart {
    raw.choose(
        &[PrimitiveRestart::None, PrimitiveRestart::Implicit, PrimitiveRestart::Explicit],
        |value| value as u32,
    )
}

pub fn read_shader_register_allocation(raw: &mut Raw) -> ShaderRegisterAllocation {
    raw.choose(
        &[ShaderRegisterAllocation::_64PerThread, ShaderRegisterAllocation::_32PerThread],
        |value| value as u32,
    )
}

pub fn read_warp_limit(raw: &mut Raw) -> WarpLimit {
    raw.choose(&[WarpLimit::None, WarpLimit::_2, WarpLimit::_4, WarpLimit::_8], |value| {
        value as u32
    })
}

pub fn read_color_buffer_internal_format(raw: &mut Raw) -> ColorBufferInternalFormat {
    raw.choose(
        &[
            ColorBufferInternalFormat::RawValue,
            ColorBufferInternalFormat::R8G8B8A8,
            ColorBufferInternalFormat::R10G10B10A2,
            ColorBufferInternalFormat::R8G8B8A2,
            ColorBufferInternalFormat::R4G4B4A4,
            ColorBufferInternalFormat::R5G6B5A0,
            ColorBufferInternalFormat::R5G5B5A1,
            ColorBufferInternalFormat::Raw8,
            ColorBufferInternalFormat::Raw16,
            ColorBufferInternalFormat::Raw32,
            ColorBufferInternalFormat::Raw64,
            ColorBufferInternalFormat::Raw128,
        ],
        |value| value as u32,
    )
}

pub fn read_color_format(raw: &mut Raw) -> ColorFormat {
    raw.choose(
        &[
            ColorFormat::Raw8,
            ColorFormat::Raw16,
            ColorFormat::Raw24,
            ColorFormat::Raw32,
            ColorFormat::Raw48,
            ColorFormat::Raw64,
            ColorFormat::Raw96,
            ColorFormat::Raw128,
            ColorFormat::Raw192,
            ColorFormat::Raw256,
            ColorFormat::Raw384,
            ColorFormat::Raw512,
            ColorFormat::Raw768,
            ColorFormat::Raw1024,
            ColorFormat::Raw1536,
            ColorFormat::Raw2048,
            ColorFormat::R8,
            ColorFormat::R8G8,
            ColorFormat::R8G8B8,
            ColorFormat::R8G8B8A8,
            ColorFormat::R4G4B4A4,
            ColorFormat::R5G6B5,
            ColorFormat::R8G8B8FromR8G8B8A2,
            ColorFormat::R10G10B10A2,
            ColorFormat::A2B10G10R10,
            ColorFormat::R5G5B5A1,
            ColorFormat::A1B5G5R5,
            ColorFormat::Native,
        ],
        |value| value as u32,
    )
}

pub fn read_zs_format(raw: &mut Raw) -> ZsFormat {
    raw.choose(
        &[
            ZsFormat::D16,
            ZsFormat::D24,
            ZsFormat::D24X8,
            ZsFormat::D24S8,
            ZsFormat::X8D24,
            ZsFormat::S8D24,
            ZsFormat::D32X8X24,
            ZsFormat::D32,
            ZsFormat::D32S8X24,
        ],
        |value| value as u32,
    )
}

pub fn read_s_format(raw: &mut Raw) -> SFormat {
    raw.choose(
        &[
            SFormat::S8,
            SFormat::S8X8,
            SFormat::S8X24,
            SFormat::X24S8,
            SFormat::X8S8,
            SFormat::X32S8X24,
        ],
        |value| value as u32,
    )
}

pub fn read_tie_break_rule(raw: &mut Raw) -> TieBreakRule {
    raw.choose(
        &[
            TieBreakRule::_0In180Out,
            TieBreakRule::_0Out180In,
            TieBreakRule::Minus180In0Out,
            TieBreakRule::Minus180Out0In,
            TieBreakRule::_90In270Out,
            TieBreakRule::_90Out270In,
            TieBreakRule::Minus90In90Out,
            TieBreakRule::Minus90Out90In,
        ],
        |value| value as u32,
    )
}

pub fn read_sample_pattern(raw: &mut Raw) -> SamplePattern {
    raw.choose(
        &[
            SamplePattern::SingleSampled,
            SamplePattern::Ordered4XGrid,
            SamplePattern::Rotated4XGrid,
            SamplePattern::D3D8XGrid,
            SamplePattern::D3D16XGrid,
        ],
        |value| value as u32,
    )
}

pub fn read_z_internal_format(raw: &mut Raw) -> ZInternalFormat {
    raw.choose(&[ZInternalFormat::D16, ZInternalFormat::D24, ZInternalFormat::D32], |value| {
        value as u32
    })
}

pub fn read_pre_post_frame_shader_mode(raw: &mut Raw) -> PrePostFrameShaderMode {
    raw.choose(
        &[
            PrePostFrameShaderMode::Never,
            PrePostFrameShaderMode::Always,
            PrePostFrameShaderMode::Intersect,
            PrePostFrameShaderMode::EarlyZsAlways,
        ],
        |value| value as u32,
    )
}

pub fn read_write_value_type(raw: &mut Raw) -> WriteValueType {
    raw.choose(
        &[
            WriteValueType::CycleCounter,
            WriteValueType::SystemTimestamp,
            WriteValueType::Zero,
            WriteValueType::Immediate8,
            WriteValueType::Immediate16,
            WriteValueType::Immediate32,
            WriteValueType::Immediate64,
        ],
        |value| value as u32,
    )
}

fn full_attribute(raw: &mut Raw) -> Attribute {
    Attribute {
        buffer_index: raw.u32(),
        offset_enable: raw.bool(),
        format: raw.pixel_format(),
        offset: raw.i32(),
    }
}
fn default_attribute(raw: &mut Raw) -> Attribute {
    Attribute::new(raw.pixel_format())
}

fn full_attribute_buffer_divisor(raw: &mut Raw) -> AttributeBufferDivisor {
    match raw.u32() {
        0 => AttributeBufferDivisor::Padded(raw.u32()),
        1 => AttributeBufferDivisor::Rp { divisor_r: raw.u32(), divisor_p: raw.u32() },
        2 => AttributeBufferDivisor::Re { divisor_r: raw.u32(), divisor_e: raw.u32() },
        other => panic!("no variant {other}"),
    }
}
fn chosen_attribute_buffer_divisor(raw: &mut Raw) -> AttributeBufferDivisor {
    match raw.u32() {
        0 => AttributeBufferDivisor::Padded(raw.u32()),
        1 => AttributeBufferDivisor::Rp { divisor_r: raw.u32(), divisor_p: raw.u32() },
        2 => AttributeBufferDivisor::Re { divisor_r: raw.u32(), divisor_e: raw.u32() },
        other => panic!("no variant {other}"),
    }
}
fn chosen_attribute_buffer(raw: &mut Raw) -> AttributeBuffer {
    let choice = chosen_attribute_buffer_divisor(raw);
    AttributeBuffer { divisor: choice, ..default_attribute_buffer(raw) }
}
fn full_attribute_buffer(raw: &mut Raw) -> AttributeBuffer {
    AttributeBuffer {
        r#type: read_attribute_type(raw),
        pointer: raw.u64(),
        stride: raw.u32(),
        size: raw.u32(),
        divisor: full_attribute_buffer_divisor(raw),
    }
}
fn default_attribute_buffer(_: &mut Raw) -> AttributeBuffer {
    AttributeBuffer::default()
}

fn full_attribute_buffer_continuation_npot(raw: &mut Raw) -> AttributeBufferContinuationNpot {
    AttributeBufferContinuationNpot {
        r#type: read_attribute_type(raw),
        divisor_numerator: raw.u32(),
        divisor: raw.u32(),
    }
}
fn default_attribute_buffer_continuation_npot(_: &mut Raw) -> AttributeBufferContinuationNpot {
    AttributeBufferContinuationNpot::default()
}

fn full_attribute_buffer_continuation_3d(raw: &mut Raw) -> AttributeBufferContinuation3D {
    AttributeBufferContinuation3D {
        r#type: read_attribute_type(raw),
        s_dimension: raw.u32(),
        t_dimension: raw.u32(),
        r_dimension: raw.u32(),
        row_stride: raw.u32(),
        slice_stride: raw.u32(),
    }
}
fn default_attribute_buffer_continuation_3d(raw: &mut Raw) -> AttributeBufferContinuation3D {
    let base = AttributeBufferContinuation3D::default();
    AttributeBufferContinuation3D {
        s_dimension: raw.u32(),
        t_dimension: raw.u32(),
        r_dimension: raw.u32(),
        ..base
    }
}

fn full_blend_function(raw: &mut Raw) -> BlendFunction {
    BlendFunction {
        a: if raw.take_zero() { None } else { Some(read_blend_operand_a(raw)) },
        negate_a: raw.bool(),
        b: read_blend_operand_b(raw),
        negate_b: raw.bool(),
        c: if raw.take_zero() { None } else { Some(read_blend_operand_c(raw)) },
        invert_c: raw.bool(),
    }
}

fn full_blend_equation(raw: &mut Raw) -> BlendEquation {
    BlendEquation {
        rgb: full_blend_function(raw),
        alpha: full_blend_function(raw),
        color_mask: raw.u32(),
    }
}
fn default_blend_equation(_: &mut Raw) -> BlendEquation {
    BlendEquation::default()
}

fn full_blend_shader(raw: &mut Raw) -> BlendShader {
    BlendShader { return_value: raw.u32(), pc: raw.u32() }
}
fn default_blend_shader(_: &mut Raw) -> BlendShader {
    BlendShader::default()
}

fn full_internal_conversion(raw: &mut Raw) -> InternalConversion {
    InternalConversion {
        memory_format: raw.pixel_format(),
        raw: raw.bool(),
        register_format: read_register_file_format(raw),
    }
}
fn default_internal_conversion(raw: &mut Raw) -> InternalConversion {
    InternalConversion::new(raw.pixel_format())
}

fn full_blend_fixed_function(raw: &mut Raw) -> BlendFixedFunction {
    BlendFixedFunction {
        num_comps: raw.u32(),
        alpha_zero_nop: raw.bool(),
        alpha_one_store: raw.bool(),
        rt: raw.u32(),
        conversion: full_internal_conversion(raw),
    }
}
fn default_blend_fixed_function(raw: &mut Raw) -> BlendFixedFunction {
    BlendFixedFunction::new(default_internal_conversion(raw))
}

fn full_internal_blend(raw: &mut Raw) -> InternalBlend {
    match raw.u32() {
        0 => InternalBlend::Shader(full_blend_shader(raw)),
        1 => InternalBlend::Opaque(full_blend_fixed_function(raw)),
        2 => InternalBlend::FixedFunction(full_blend_fixed_function(raw)),
        3 => InternalBlend::Off,
        other => panic!("no variant {other}"),
    }
}
fn default_internal_blend(raw: &mut Raw) -> InternalBlend {
    match raw.u32() {
        0 => InternalBlend::Shader(default_blend_shader(raw)),
        1 => InternalBlend::Opaque(default_blend_fixed_function(raw)),
        2 => InternalBlend::FixedFunction(default_blend_fixed_function(raw)),
        3 => InternalBlend::Off,
        other => panic!("no variant {other}"),
    }
}

fn full_blend(raw: &mut Raw) -> Blend {
    Blend {
        load_destination: raw.bool(),
        alpha_to_one: raw.bool(),
        enable: raw.bool(),
        srgb: raw.bool(),
        round_to_fb_precision: raw.bool(),
        blend_constant: raw.u32(),
        equation: full_blend_equation(raw),
        internal: full_internal_blend(raw),
    }
}
fn default_blend(raw: &mut Raw) -> Blend {
    Blend::new(default_internal_blend(raw))
}

fn full_invocation(raw: &mut Raw) -> Invocation {
    Invocation {
        invocations: raw.u32(),
        size_y_shift: raw.u32(),
        size_z_shift: raw.u32(),
        workgroups_x_shift: raw.u32(),
        workgroups_y_shift: raw.u32(),
        workgroups_z_shift: raw.u32(),
        thread_group_split: raw.u32(),
    }
}
fn default_invocation(_: &mut Raw) -> Invocation {
    Invocation::default()
}

fn full_primitive(raw: &mut Raw) -> Primitive {
    Primitive {
        draw_mode: read_draw_mode(raw),
        index_type: read_index_type(raw),
        point_size_array_format: read_point_size_array_format(raw),
        primitive_index_enable: raw.bool(),
        primitive_index_writeback: raw.bool(),
        first_provoking_vertex: raw.bool(),
        low_depth_cull: raw.bool(),
        high_depth_cull: raw.bool(),
        secondary_shader: raw.bool(),
        primitive_restart: read_primitive_restart(raw),
        job_task_split: raw.u32(),
        base_vertex_offset: raw.i32(),
        primitive_restart_index: raw.u32(),
        index_count: raw.u32(),
        indices: raw.u64(),
    }
}
fn default_primitive(raw: &mut Raw) -> Primitive {
    let base = Primitive::default();
    Primitive { index_count: raw.u32(), ..base }
}

fn full_draw(raw: &mut Raw) -> Draw {
    Draw {
        four_components_per_vertex: raw.bool(),
        draw_descriptor_is_64b: raw.bool(),
        occlusion_query: read_occlusion_mode(raw),
        front_face_ccw: raw.bool(),
        cull_front_face: raw.bool(),
        cull_back_face: raw.bool(),
        flat_shading_vertex: raw.u32(),
        exclude_filtered_perf_counters: raw.bool(),
        primitive_barrier: raw.bool(),
        clean_fragment_write: raw.bool(),
        instance_size: raw.u32(),
        instance_primitive_size: raw.u32(),
        offset_start: raw.i32(),
        primitive_index_base: raw.i32(),
        position: raw.u64(),
        uniform_buffers: raw.u64(),
        textures: raw.u64(),
        samplers: raw.u64(),
        push_uniforms: raw.u64(),
        state: raw.u64(),
        attribute_buffers: raw.u64(),
        attributes: raw.u64(),
        varying_buffers: raw.u64(),
        varyings: raw.u64(),
        viewport: raw.u64(),
        occlusion: raw.u64(),
        thread_storage: raw.u64(),
    }
}
fn default_draw(_: &mut Raw) -> Draw {
    Draw::default()
}

fn full_surface_with_stride(raw: &mut Raw) -> SurfaceWithStride {
    SurfaceWithStride { pointer: raw.u64(), row_stride: raw.i32(), surface_stride: raw.i32() }
}
fn default_surface_with_stride(_: &mut Raw) -> SurfaceWithStride {
    SurfaceWithStride::default()
}

fn full_multiplanar_surface(raw: &mut Raw) -> MultiplanarSurface {
    MultiplanarSurface {
        plane_0_pointer: raw.u64(),
        plane_0_row_stride: raw.i32(),
        plane_1_2_row_stride: raw.i32(),
        plane_1_pointer: raw.u64(),
        plane_2_pointer: raw.u64(),
    }
}
fn default_multiplanar_surface(_: &mut Raw) -> MultiplanarSurface {
    MultiplanarSurface::default()
}

fn full_sampler(raw: &mut Raw) -> Sampler {
    Sampler {
        r#type: raw.u32(),
        wrap_mode_r: read_wrap_mode(raw),
        wrap_mode_t: read_wrap_mode(raw),
        wrap_mode_s: read_wrap_mode(raw),
        round_to_nearest_even: raw.bool(),
        srgb_override: raw.bool(),
        seamless_cube_map: raw.bool(),
        clamp_integer_coordinates: raw.bool(),
        normalized_coordinates: raw.bool(),
        clamp_integer_array_indices: raw.bool(),
        minify_nearest: raw.bool(),
        magnify_nearest: raw.bool(),
        magnify_cutoff: raw.bool(),
        mipmap_mode: read_mipmap_mode(raw),
        minimum_lod: raw.f32(),
        compare_function: read_func(raw),
        maximum_lod: raw.f32(),
        lod_bias: raw.f32(),
        maximum_anisotropy: raw.u32(),
        lod_algorithm: read_lod_algorithm(raw),
        border_color_r: raw.u32(),
        border_color_g: raw.u32(),
        border_color_b: raw.u32(),
        border_color_a: raw.u32(),
    }
}
fn default_sampler(_: &mut Raw) -> Sampler {
    Sampler::default()
}

fn full_texture(raw: &mut Raw) -> Texture {
    Texture {
        r#type: raw.u32(),
        dimension: read_texture_dimension(raw),
        sample_corner_position: raw.bool(),
        normalize_coordinates: raw.bool(),
        format: raw.pixel_format(),
        width: raw.u32(),
        height: raw.u32(),
        swizzle: raw.swizzle(),
        texel_ordering: read_texture_layout(raw),
        levels: raw.u32(),
        minimum_level: raw.u32(),
        minimum_lod: raw.f32(),
        sample_count: raw.u32(),
        maximum_lod: raw.f32(),
        surfaces: raw.u64(),
        array_size: raw.u32(),
        depth: raw.u32(),
    }
}
fn default_texture(raw: &mut Raw) -> Texture {
    let base = Texture::new(raw.pixel_format(), raw.swizzle(), read_texture_layout(raw));
    Texture { width: raw.u32(), height: raw.u32(), ..base }
}

fn full_renderer_properties(raw: &mut Raw) -> RendererProperties {
    RendererProperties {
        uniform_buffer_count: raw.u32(),
        depth_source: read_depth_source(raw),
        shader_contains_barrier: raw.bool(),
        shader_register_allocation: read_shader_register_allocation(raw),
        secondary_shader_register_allocation: read_shader_register_allocation(raw),
        shader_modifies_coverage: raw.bool(),
        allow_forward_pixel_to_kill: raw.bool(),
        allow_forward_pixel_to_be_killed: raw.bool(),
        pixel_kill_operation: read_pixel_kill(raw),
        zs_update_operation: read_pixel_kill(raw),
        point_sprite_coord_origin_max_y: raw.bool(),
        stencil_from_shader: raw.bool(),
        shader_wait_dependency_6: raw.bool(),
        shader_wait_dependency_7: raw.bool(),
    }
}
fn default_renderer_properties(_: &mut Raw) -> RendererProperties {
    RendererProperties::default()
}

fn full_compute_preload(raw: &mut Raw) -> ComputePreload {
    ComputePreload {
        pc: raw.bool(),
        local_invocation_xy: raw.bool(),
        local_invocation_z: raw.bool(),
        work_group_x: raw.bool(),
        work_group_y: raw.bool(),
        work_group_z: raw.bool(),
        global_invocation_x: raw.bool(),
        global_invocation_y: raw.bool(),
        global_invocation_z: raw.bool(),
    }
}
fn default_compute_preload(_: &mut Raw) -> ComputePreload {
    ComputePreload::default()
}

fn full_vertex_preload(raw: &mut Raw) -> VertexPreload {
    VertexPreload {
        warp_limit: read_warp_limit(raw),
        pc: raw.bool(),
        position_result_address_lo: raw.bool(),
        position_result_address_hi: raw.bool(),
        vertex_id: raw.bool(),
        instance_id: raw.bool(),
    }
}
fn default_vertex_preload(_: &mut Raw) -> VertexPreload {
    VertexPreload::default()
}

fn full_fragment_preload(raw: &mut Raw) -> FragmentPreload {
    FragmentPreload {
        pc: raw.bool(),
        coverage: raw.bool(),
        primitive_id: raw.bool(),
        primitive_flags: raw.bool(),
        fragment_position: raw.bool(),
        sample_mask_id: raw.bool(),
    }
}
fn default_fragment_preload(_: &mut Raw) -> FragmentPreload {
    FragmentPreload::default()
}

fn full_stage_preload(raw: &mut Raw) -> StagePreload {
    match raw.u32() {
        0 => StagePreload::Compute(full_compute_preload(raw)),
        1 => StagePreload::Vertex(full_vertex_preload(raw)),
        2 => StagePreload::Fragment(full_fragment_preload(raw)),
        other => panic!("no variant {other}"),
    }
}
fn chosen_stage_preload(raw: &mut Raw) -> StagePreload {
    match raw.u32() {
        0 => StagePreload::Compute(default_compute_preload(raw)),
        1 => StagePreload::Vertex(default_vertex_preload(raw)),
        2 => StagePreload::Fragment(default_fragment_preload(raw)),
        other => panic!("no variant {other}"),
    }
}
fn chosen_preload(raw: &mut Raw) -> Preload {
    let choice = chosen_stage_preload(raw);
    Preload { stage: choice, ..default_preload(raw) }
}
fn full_preload(raw: &mut Raw) -> Preload {
    Preload { stage: full_stage_preload(raw), uniform_count: raw.u32() }
}
fn default_preload(_: &mut Raw) -> Preload {
    Preload::default()
}

fn full_shader(raw: &mut Raw) -> Shader {
    Shader {
        shader: raw.u64(),
        sampler_count: raw.u32(),
        texture_count: raw.u32(),
        attribute_count: raw.u32(),
        varying_count: raw.u32(),
    }
}
fn default_shader(_: &mut Raw) -> Shader {
    Shader::default()
}

fn full_multisample_misc(raw: &mut Raw) -> MultisampleMisc {
    MultisampleMisc {
        sample_mask: raw.u32(),
        multisample_enable: raw.bool(),
        multisample_late_coverage: raw.bool(),
        evaluate_per_sample: raw.bool(),
        fixed_function_depth_range_fixed: raw.bool(),
        shader_depth_range_fixed: raw.bool(),
        overdraw_alpha1: raw.bool(),
        overdraw_alpha0: raw.bool(),
        depth_function: read_func(raw),
        depth_write_mask: raw.bool(),
        fixed_function_near_discard: raw.bool(),
        fixed_function_far_discard: raw.bool(),
        fragment_near_discard: raw.bool(),
        fragment_far_discard: raw.bool(),
    }
}
fn default_multisample_misc(_: &mut Raw) -> MultisampleMisc {
    MultisampleMisc::default()
}

fn full_stencil_mask_misc(raw: &mut Raw) -> StencilMaskMisc {
    StencilMaskMisc {
        stencil_mask_front: raw.u32(),
        stencil_mask_back: raw.u32(),
        stencil_enable: raw.bool(),
        alpha_to_coverage: raw.bool(),
        alpha_to_coverage_invert: raw.bool(),
        alpha_test_compare_function: read_func(raw),
        force_seamless_cubemaps: raw.bool(),
        front_facing_depth_bias: raw.bool(),
        back_facing_depth_bias: raw.bool(),
        aligned_line_ends: raw.bool(),
        point_snap: raw.bool(),
    }
}
fn default_stencil_mask_misc(_: &mut Raw) -> StencilMaskMisc {
    StencilMaskMisc::default()
}

fn full_stencil(raw: &mut Raw) -> Stencil {
    Stencil {
        reference_value: raw.u32(),
        mask: raw.u32(),
        compare_function: read_func(raw),
        stencil_fail: read_stencil_op(raw),
        depth_fail: read_stencil_op(raw),
        depth_pass: read_stencil_op(raw),
    }
}
fn default_stencil(_: &mut Raw) -> Stencil {
    Stencil::default()
}

fn full_ld_var_preload(raw: &mut Raw) -> LdVarPreload {
    LdVarPreload {
        varying_index: raw.u32(),
        register_format: read_message_preload_register_format(raw),
        num_components: raw.u32(),
    }
}
fn default_ld_var_preload(_: &mut Raw) -> LdVarPreload {
    LdVarPreload::default()
}

fn full_var_tex_preload(raw: &mut Raw) -> VarTexPreload {
    VarTexPreload {
        varying_index: raw.u32(),
        texture_index: raw.u32(),
        register_format: read_message_preload_register_format(raw),
        skip: raw.bool(),
        zero_lod: raw.bool(),
    }
}
fn default_var_tex_preload(_: &mut Raw) -> VarTexPreload {
    VarTexPreload::default()
}

fn full_message_preload(raw: &mut Raw) -> MessagePreload {
    match raw.u32() {
        0 => MessagePreload::Disabled,
        1 => MessagePreload::LdVar(full_ld_var_preload(raw)),
        2 => MessagePreload::VarTex(full_var_tex_preload(raw)),
        other => panic!("no variant {other}"),
    }
}
fn chosen_message_preload(raw: &mut Raw) -> MessagePreload {
    match raw.u32() {
        0 => MessagePreload::Disabled,
        1 => MessagePreload::LdVar(default_ld_var_preload(raw)),
        2 => MessagePreload::VarTex(default_var_tex_preload(raw)),
        other => panic!("no variant {other}"),
    }
}
fn default_message_preload(_: &mut Raw) -> MessagePreload {
    MessagePreload::default()
}

fn full_secondary_shader_or_message_preloads(raw: &mut Raw) -> SecondaryShaderOrMessagePreloads {
    match raw.u32() {
        0 => SecondaryShaderOrMessagePreloads::SecondaryShader(raw.u64()),
        1 => SecondaryShaderOrMessagePreloads::MessagePreloads {
            message_preload_1: full_message_preload(raw),
            message_preload_2: full_message_preload(raw),
        },
        other => panic!("no variant {other}"),
    }
}
fn chosen_secondary_shader_or_message_preloads(raw: &mut Raw) -> SecondaryShaderOrMessagePreloads {
    match raw.u32() {
        0 => SecondaryShaderOrMessagePreloads::SecondaryShader(raw.u64()),
        1 => SecondaryShaderOrMessagePreloads::MessagePreloads {
            message_preload_1: default_message_preload(raw),
            message_preload_2: default_message_preload(raw),
        },
        other => panic!("no variant {other}"),
    }
}
fn chosen_renderer_state(raw: &mut Raw) -> RendererState {
    let choice = chosen_secondary_shader_or_message_preloads(raw);
    RendererState { secondary_shader_or_message_preloads: choice, ..default_renderer_state(raw) }
}
fn full_renderer_state(raw: &mut Raw) -> RendererState {
    RendererState {
        shader: full_shader(raw),
        properties: full_renderer_properties(raw),
        depth_units: raw.f32(),
        depth_factor: raw.f32(),
        depth_bias_clamp: raw.f32(),
        multisample_misc: full_multisample_misc(raw),
        stencil_mask_misc: full_stencil_mask_misc(raw),
        stencil_front: full_stencil(raw),
        stencil_back: full_stencil(raw),
        preload: full_preload(raw),
        secondary_preload: full_preload(raw),
        secondary_shader_or_message_preloads: full_secondary_shader_or_message_preloads(raw),
    }
}
fn default_renderer_state(_: &mut Raw) -> RendererState {
    RendererState::default()
}

fn full_uniform_buffer(raw: &mut Raw) -> UniformBuffer {
    UniformBuffer { entries: raw.u32(), pointer: raw.u64() }
}
fn default_uniform_buffer(raw: &mut Raw) -> UniformBuffer {
    let base = UniformBuffer::default();
    UniformBuffer { entries: raw.u32(), ..base }
}

fn full_viewport(raw: &mut Raw) -> Viewport {
    Viewport {
        minimum_x: raw.f32(),
        minimum_y: raw.f32(),
        maximum_x: raw.f32(),
        maximum_y: raw.f32(),
        minimum_z: raw.f32(),
        maximum_z: raw.f32(),
        scissor_minimum_x: raw.u32(),
        scissor_minimum_y: raw.u32(),
        scissor_maximum_x: raw.u32(),
        scissor_maximum_y: raw.u32(),
    }
}
fn default_viewport(_: &mut Raw) -> Viewport {
    Viewport::default()
}

fn full_local_storage(raw: &mut Raw) -> LocalStorage {
    LocalStorage {
        tls_size: raw.u32(),
        tls_initial_stack_pointer_offset: raw.u32(),
        wls_instances: raw.u32(),
        wls_size_base: raw.u32(),
        wls_size_scale: raw.u32(),
        tls_base_pointer: raw.u64(),
        wls_base_pointer: raw.u64(),
    }
}
fn default_local_storage(_: &mut Raw) -> LocalStorage {
    LocalStorage::default()
}

fn full_rt_buffer(raw: &mut Raw) -> RtBuffer {
    RtBuffer { base: raw.u64(), row_stride: raw.u32(), surface_stride: raw.u32() }
}
fn default_rt_buffer(_: &mut Raw) -> RtBuffer {
    RtBuffer::default()
}

fn full_framebuffer_parameters(raw: &mut Raw) -> FramebufferParameters {
    FramebufferParameters {
        pre_frame_0: read_pre_post_frame_shader_mode(raw),
        pre_frame_1: read_pre_post_frame_shader_mode(raw),
        post_frame: read_pre_post_frame_shader_mode(raw),
        sample_locations: raw.u64(),
        frame_shader_dcds: raw.u64(),
        width: raw.u32(),
        height: raw.u32(),
        bound_min_x: raw.u32(),
        bound_min_y: raw.u32(),
        bound_max_x: raw.u32(),
        bound_max_y: raw.u32(),
        sample_count: raw.u32(),
        sample_pattern: read_sample_pattern(raw),
        tie_break_rule: read_tie_break_rule(raw),
        effective_tile_size: raw.u32(),
        x_downsampling_scale: raw.u32(),
        y_downsampling_scale: raw.u32(),
        render_target_count: raw.u32(),
        color_buffer_allocation: raw.u32(),
        s_clear: raw.u32(),
        s_write_enable: raw.bool(),
        s_preload_enable: raw.bool(),
        s_unload_enable: raw.bool(),
        z_internal_format: read_z_internal_format(raw),
        z_write_enable: raw.bool(),
        z_preload_enable: raw.bool(),
        z_unload_enable: raw.bool(),
        has_zs_crc_extension: raw.bool(),
        empty_tile_read_enable: raw.bool(),
        empty_tile_write_enable: raw.bool(),
        crc_read_enable: raw.bool(),
        crc_write_enable: raw.bool(),
        z_clear: raw.f32(),
        tiler: raw.u64(),
    }
}
fn default_framebuffer_parameters(raw: &mut Raw) -> FramebufferParameters {
    let base = FramebufferParameters::default();
    FramebufferParameters {
        width: raw.u32(),
        height: raw.u32(),
        effective_tile_size: raw.u32(),
        render_target_count: raw.u32(),
        ..base
    }
}

fn full_crc(raw: &mut Raw) -> Crc {
    Crc { base: raw.u64(), row_stride: raw.u32(), render_target: raw.u32(), clear_color: raw.u64() }
}
fn default_crc(_: &mut Raw) -> Crc {
    Crc::default()
}

fn full_zs_target(raw: &mut Raw) -> ZsTarget {
    ZsTarget {
        write_format: read_zs_format(raw),
        block_format: read_block_format(raw),
        msaa: read_msaa(raw),
        clean_tile_write_enable: raw.bool(),
        base: raw.u64(),
        row_stride: raw.u32(),
        surface_stride: raw.u32(),
    }
}
fn default_zs_target(raw: &mut Raw) -> ZsTarget {
    ZsTarget::new(read_zs_format(raw))
}

fn full_afbc_zs_target(raw: &mut Raw) -> AfbcZsTarget {
    AfbcZsTarget {
        write_format: read_zs_format(raw),
        block_format: read_block_format(raw),
        msaa: read_msaa(raw),
        clean_tile_write_enable: raw.bool(),
        reverse_issue_order: raw.bool(),
        header: raw.u64(),
        header_row_stride: raw.u32(),
        body: raw.u64(),
    }
}
fn default_afbc_zs_target(raw: &mut Raw) -> AfbcZsTarget {
    AfbcZsTarget::new(read_zs_format(raw))
}

fn full_s_target(raw: &mut Raw) -> STarget {
    STarget {
        clean_tile_write_enable: raw.bool(),
        write_format: read_s_format(raw),
        block_format: read_block_format(raw),
        msaa: read_msaa(raw),
        base: raw.u64(),
        row_stride: raw.u32(),
        surface_stride: raw.u32(),
    }
}
fn default_s_target(raw: &mut Raw) -> STarget {
    STarget::new(read_s_format(raw))
}

fn full_zs_crc_extension_target(raw: &mut Raw) -> ZsCrcExtensionTarget {
    match raw.u32() {
        0 => ZsCrcExtensionTarget::Zs(full_zs_target(raw)),
        1 => ZsCrcExtensionTarget::AfbcZs(full_afbc_zs_target(raw)),
        2 => ZsCrcExtensionTarget::S(full_s_target(raw)),
        other => panic!("no variant {other}"),
    }
}
fn default_zs_crc_extension_target(raw: &mut Raw) -> ZsCrcExtensionTarget {
    match raw.u32() {
        0 => ZsCrcExtensionTarget::Zs(default_zs_target(raw)),
        1 => ZsCrcExtensionTarget::AfbcZs(default_afbc_zs_target(raw)),
        2 => ZsCrcExtensionTarget::S(default_s_target(raw)),
        other => panic!("no variant {other}"),
    }
}
fn full_zs_crc_extension(raw: &mut Raw) -> ZsCrcExtension {
    ZsCrcExtension { crc: full_crc(raw), target: full_zs_crc_extension_target(raw) }
}
fn default_zs_crc_extension(raw: &mut Raw) -> ZsCrcExtension {
    ZsCrcExtension::new(default_zs_crc_extension_target(raw))
}

fn full_rt_clear(raw: &mut Raw) -> RtClear {
    RtClear { color_0: raw.u32(), color_1: raw.u32(), color_2: raw.u32(), color_3: raw.u32() }
}
fn default_rt_clear(_: &mut Raw) -> RtClear {
    RtClear::default()
}

fn full_rgb_render_target(raw: &mut Raw) -> RgbRenderTarget {
    RgbRenderTarget {
        internal_buffer_offset: raw.u32(),
        yuv_enable: raw.bool(),
        dithered_clear: raw.bool(),
        internal_format: read_color_buffer_internal_format(raw),
        write_enable: raw.bool(),
        writeback_format: read_color_format(raw),
        writeback_block_format: read_block_format(raw),
        writeback_msaa: read_msaa(raw),
        srgb: raw.bool(),
        dithering_enable: raw.bool(),
        swizzle: raw.swizzle(),
        clean_tile_write_enable: raw.bool(),
        writeback_buffer: full_rt_buffer(raw),
        clear: full_rt_clear(raw),
    }
}
fn default_rgb_render_target(raw: &mut Raw) -> RgbRenderTarget {
    RgbRenderTarget::new(raw.swizzle())
}

fn full_yuv_render_target(raw: &mut Raw) -> YuvRenderTarget {
    YuvRenderTarget {
        internal_buffer_offset: raw.u32(),
        yuv_enable: raw.bool(),
        dithered_clear: raw.bool(),
        internal_format: read_color_buffer_internal_format(raw),
        write_enable: raw.bool(),
        writeback_format: read_color_format(raw),
        writeback_block_format: read_block_format(raw),
        writeback_msaa: read_msaa(raw),
        srgb: raw.bool(),
        dithering_enable: raw.bool(),
        swizzle: raw.swizzle(),
        clean_tile_write_enable: raw.bool(),
        yuv_swizzle: read_yuv_swizzle(raw),
        full_range: raw.bool(),
        conversion_mode: read_yuv_conversion_mode(raw),
        cr_siting: read_yuv_cr_siting(raw),
        unsigned_cr_range: raw.bool(),
        plane_0_base: raw.u64(),
        plane_1_base: raw.u64(),
        plane_2_base: raw.u64(),
        plane_0_stride: raw.u32(),
        plane_1_2_stride: raw.u32(),
        clear: full_rt_clear(raw),
    }
}
fn default_yuv_render_target(raw: &mut Raw) -> YuvRenderTarget {
    YuvRenderTarget::new(raw.swizzle())
}

fn full_afbc_rgb_render_target(raw: &mut Raw) -> AfbcRgbRenderTarget {
    AfbcRgbRenderTarget {
        internal_buffer_offset: raw.u32(),
        yuv_enable: raw.bool(),
        dithered_clear: raw.bool(),
        internal_format: read_color_buffer_internal_format(raw),
        write_enable: raw.bool(),
        writeback_format: read_color_format(raw),
        writeback_block_format: read_block_format(raw),
        writeback_msaa: read_msaa(raw),
        srgb: raw.bool(),
        dithering_enable: raw.bool(),
        swizzle: raw.swizzle(),
        clean_tile_write_enable: raw.bool(),
        header: raw.u64(),
        row_stride: raw.u32(),
        chunk_size: raw.u32(),
        split_block: raw.bool(),
        wide_block: raw.bool(),
        reverse_issue_order: raw.bool(),
        yuv_transform: raw.bool(),
        body: raw.u64(),
        body_size: raw.u32(),
        clear: full_rt_clear(raw),
    }
}
fn default_afbc_rgb_render_target(raw: &mut Raw) -> AfbcRgbRenderTarget {
    AfbcRgbRenderTarget::new(raw.swizzle())
}

fn full_afbc_yuv_render_target(raw: &mut Raw) -> AfbcYuvRenderTarget {
    AfbcYuvRenderTarget {
        internal_buffer_offset: raw.u32(),
        yuv_enable: raw.bool(),
        dithered_clear: raw.bool(),
        internal_format: read_color_buffer_internal_format(raw),
        write_enable: raw.bool(),
        writeback_format: read_color_format(raw),
        writeback_block_format: read_block_format(raw),
        writeback_msaa: read_msaa(raw),
        srgb: raw.bool(),
        dithering_enable: raw.bool(),
        swizzle: raw.swizzle(),
        clean_tile_write_enable: raw.bool(),
        yuv_swizzle: read_yuv_swizzle(raw),
        full_range: raw.bool(),
        conversion_mode: read_yuv_conversion_mode(raw),
        cr_siting: read_yuv_cr_siting(raw),
        unsigned_cr_range: raw.bool(),
        header: raw.u64(),
        row_stride: raw.u32(),
        chunk_size: raw.u32(),
        split_block: raw.bool(),
        wide_block: raw.bool(),
        reverse_issue_order: raw.bool(),
        yuv_transform: raw.bool(),
        body: raw.u64(),
        body_size: raw.u32(),
        clear: full_rt_clear(raw),
    }
}
fn default_afbc_yuv_render_target(raw: &mut Raw) -> AfbcYuvRenderTarget {
    AfbcYuvRenderTarget::new(raw.swizzle())
}

fn full_render_target(raw: &mut Raw) -> RenderTarget {
    match raw.u32() {
        0 => RenderTarget::Rgb(full_rgb_render_target(raw)),
        1 => RenderTarget::Yuv(full_yuv_render_target(raw)),
        2 => RenderTarget::AfbcRgb(full_afbc_rgb_render_target(raw)),
        3 => RenderTarget::AfbcYuv(full_afbc_yuv_render_target(raw)),
        other => panic!("no variant {other}"),
    }
}
fn default_render_target(raw: &mut Raw) -> RenderTarget {
    match raw.u32() {
        0 => RenderTarget::Rgb(default_rgb_render_target(raw)),
        1 => RenderTarget::Yuv(default_yuv_render_target(raw)),
        2 => RenderTarget::AfbcRgb(default_afbc_rgb_render_target(raw)),
        3 => RenderTarget::AfbcYuv(default_afbc_yuv_render_target(raw)),
        other => panic!("no variant {other}"),
    }
}

fn full_tiler_heap(raw: &mut Raw) -> TilerHeap {
    TilerHeap { size: raw.u32(), base: raw.u64(), bottom: raw.u64(), top: raw.u64() }
}
fn default_tiler_heap(_: &mut Raw) -> TilerHeap {
    TilerHeap::default()
}

fn full_tiler_weights(raw: &mut Raw) -> TilerWeights {
    TilerWeights {
        weight0: raw.u32(),
        weight1: raw.u32(),
        weight2: raw.u32(),
        weight3: raw.u32(),
        weight4: raw.u32(),
        weight5: raw.u32(),
        weight6: raw.u32(),
        weight7: raw.u32(),
    }
}
fn default_tiler_weights(_: &mut Raw) -> TilerWeights {
    TilerWeights::default()
}

fn full_tiler_state(raw: &mut Raw) -> TilerState {
    TilerState {
        word0: raw.u32(),
        word1: raw.u32(),
        word2: raw.u32(),
        word3: raw.u32(),
        word4: raw.u32(),
        word5: raw.u32(),
        word6: raw.u32(),
        word7: raw.u32(),
        word8: raw.u32(),
        word9: raw.u32(),
        word10: raw.u32(),
        word11: raw.u32(),
        word12: raw.u32(),
        word13: raw.u32(),
        word14: raw.u32(),
        word15: raw.u32(),
    }
}
fn default_tiler_state(_: &mut Raw) -> TilerState {
    TilerState::default()
}

fn full_tiler_context(raw: &mut Raw) -> TilerContext {
    TilerContext {
        polygon_list: raw.u64(),
        hierarchy_mask: raw.u32(),
        sample_pattern: read_sample_pattern(raw),
        update_cost_table: raw.bool(),
        fb_width: raw.u32(),
        fb_height: raw.u32(),
        heap: raw.u64(),
        weights: full_tiler_weights(raw),
        state: full_tiler_state(raw),
    }
}
fn default_tiler_context(raw: &mut Raw) -> TilerContext {
    let base = TilerContext::default();
    TilerContext { fb_width: raw.u32(), fb_height: raw.u32(), ..base }
}

fn full_framebuffer_pointer(raw: &mut Raw) -> FramebufferPointer {
    FramebufferPointer {
        r#type: raw.bool(),
        zs_crc_extension_present: raw.bool(),
        render_target_count: raw.u32(),
        pointer: raw.u64(),
    }
}
fn default_framebuffer_pointer(raw: &mut Raw) -> FramebufferPointer {
    let base = FramebufferPointer::default();
    FramebufferPointer { render_target_count: raw.u32(), ..base }
}

fn full_job_header(raw: &mut Raw) -> JobHeader {
    JobHeader {
        exception_status: raw.u32(),
        first_incomplete_task: raw.u32(),
        fault_pointer: raw.u64(),
        is_64b: raw.bool(),
        r#type: read_job_type(raw),
        barrier: raw.bool(),
        invalidate_cache: raw.bool(),
        suppress_prefetch: raw.bool(),
        enable_texture_mapper: raw.bool(),
        relax_dependency_1: raw.bool(),
        relax_dependency_2: raw.bool(),
        index: raw.u32(),
        dependency_1: raw.u32(),
        dependency_2: raw.u32(),
        next: raw.u64(),
    }
}
fn default_job_header(_: &mut Raw) -> JobHeader {
    JobHeader::default()
}

fn full_fragment_job_payload(raw: &mut Raw) -> FragmentJobPayload {
    FragmentJobPayload {
        bound_min_x: raw.u32(),
        bound_min_y: raw.u32(),
        bound_max_x: raw.u32(),
        bound_max_y: raw.u32(),
        has_tile_enable_map: raw.bool(),
        framebuffer: raw.u64(),
        tile_enable_map: raw.u64(),
        tile_enable_map_row_stride: raw.u32(),
    }
}
fn default_fragment_job_payload(_: &mut Raw) -> FragmentJobPayload {
    FragmentJobPayload::default()
}

fn full_write_value_job_payload(raw: &mut Raw) -> WriteValueJobPayload {
    WriteValueJobPayload {
        address: raw.u64(),
        r#type: read_write_value_type(raw),
        immediate_value: raw.u64(),
    }
}
fn default_write_value_job_payload(raw: &mut Raw) -> WriteValueJobPayload {
    WriteValueJobPayload::new(read_write_value_type(raw))
}

fn full_cache_flush_job_payload(raw: &mut Raw) -> CacheFlushJobPayload {
    CacheFlushJobPayload {
        clean_shader_core_ls: raw.bool(),
        invalidate_shader_core_ls: raw.bool(),
        invalidate_shader_core_other: raw.bool(),
        job_manager_clean: raw.bool(),
        job_manager_invalidate: raw.bool(),
        tiler_clean: raw.bool(),
        tiler_invalidate: raw.bool(),
        l2_clean: raw.bool(),
        l2_invalidate: raw.bool(),
    }
}
fn default_cache_flush_job_payload(_: &mut Raw) -> CacheFlushJobPayload {
    CacheFlushJobPayload::default()
}

fn full_compute_job_parameters(raw: &mut Raw) -> ComputeJobParameters {
    ComputeJobParameters { job_task_split: raw.u32() }
}
fn default_compute_job_parameters(_: &mut Raw) -> ComputeJobParameters {
    ComputeJobParameters::default()
}

fn full_primitive_size(raw: &mut Raw) -> PrimitiveSize {
    match raw.u32() {
        0 => PrimitiveSize::FixedSized(raw.f32()),
        1 => PrimitiveSize::SizeArray(raw.u64()),
        other => panic!("no variant {other}"),
    }
}
fn chosen_primitive_size(raw: &mut Raw) -> PrimitiveSize {
    match raw.u32() {
        0 => PrimitiveSize::FixedSized(raw.f32()),
        1 => PrimitiveSize::SizeArray(raw.u64()),
        other => panic!("no variant {other}"),
    }
}
fn default_primitive_size(_: &mut Raw) -> PrimitiveSize {
    PrimitiveSize::default()
}

fn full_tiler_pointer(raw: &mut Raw) -> TilerPointer {
    TilerPointer { address: raw.u64() }
}
fn default_tiler_pointer(_: &mut Raw) -> TilerPointer {
    TilerPointer::default()
}

fn full_framebuffer(raw: &mut Raw) -> Framebuffer {
    Framebuffer { parameters: full_framebuffer_parameters(raw) }
}
fn default_framebuffer(raw: &mut Raw) -> Framebuffer {
    Framebuffer { parameters: default_framebuffer_parameters(raw) }
}

fn full_fragment_job(raw: &mut Raw) -> FragmentJob {
    FragmentJob { header: full_job_header(raw), payload: full_fragment_job_payload(raw) }
}
fn default_fragment_job(_: &mut Raw) -> FragmentJob {
    FragmentJob::default()
}

fn full_write_value_job(raw: &mut Raw) -> WriteValueJob {
    WriteValueJob { header: full_job_header(raw), payload: full_write_value_job_payload(raw) }
}
fn default_write_value_job(raw: &mut Raw) -> WriteValueJob {
    WriteValueJob { header: default_job_header(raw), payload: default_write_value_job_payload(raw) }
}

fn full_cache_flush_job(raw: &mut Raw) -> CacheFlushJob {
    CacheFlushJob { header: full_job_header(raw), payload: full_cache_flush_job_payload(raw) }
}
fn default_cache_flush_job(_: &mut Raw) -> CacheFlushJob {
    CacheFlushJob::default()
}

fn full_compute_job(raw: &mut Raw) -> ComputeJob {
    ComputeJob {
        header: full_job_header(raw),
        invocation: full_invocation(raw),
        parameters: full_compute_job_parameters(raw),
        draw: full_draw(raw),
    }
}
fn default_compute_job(_: &mut Raw) -> ComputeJob {
    ComputeJob::default()
}

fn full_tiler_job(raw: &mut Raw) -> TilerJob {
    TilerJob {
        header: full_job_header(raw),
        invocation: full_invocation(raw),
        primitive: full_primitive(raw),
        primitive_size: full_primitive_size(raw),
        tiler: full_tiler_pointer(raw),
        draw: full_draw(raw),
    }
}
fn default_tiler_job(raw: &mut Raw) -> TilerJob {
    TilerJob {
        header: default_job_header(raw),
        invocation: default_invocation(raw),
        primitive: default_primitive(raw),
        primitive_size: default_primitive_size(raw),
        tiler: default_tiler_pointer(raw),
        draw: default_draw(raw),
    }
}

fn full_indexed_vertex_job(raw: &mut Raw) -> IndexedVertexJob {
    IndexedVertexJob {
        header: full_job_header(raw),
        invocation: full_invocation(raw),
        primitive: full_primitive(raw),
        primitive_size: full_primitive_size(raw),
        tiler: full_tiler_pointer(raw),
        fragment_draw: full_draw(raw),
        vertex_draw: full_draw(raw),
    }
}
fn default_indexed_vertex_job(raw: &mut Raw) -> IndexedVertexJob {
    IndexedVertexJob {
        header: default_job_header(raw),
        invocation: default_invocation(raw),
        primitive: default_primitive(raw),
        primitive_size: default_primitive_size(raw),
        tiler: default_tiler_pointer(raw),
        fragment_draw: default_draw(raw),
        vertex_draw: default_draw(raw),
    }
}
