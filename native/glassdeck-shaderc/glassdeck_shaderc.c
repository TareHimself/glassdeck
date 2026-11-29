/*
 * Compiles one SPIR-V vertex and fragment pair to Mali-G52 r1 machine code. See README.md.
 *
 * The order of the lowering passes, and parts of them, come from Mesa 26.3.1's
 * src/panfrost/vulkan/panvk_vX_shader.c, panvk_vX_nir_lower_descriptors.c and
 * src/vulkan/runtime/vk_nir.c. Their copyright holders and licence are in LICENSE.mesa.
 *
 * SPDX-License-Identifier: MIT
 */

#include <getopt.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "compiler/glsl_types.h"
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/spirv/nir_spirv.h"
#include "compiler/spirv/spirv_info.h"
#include "panfrost/compiler/pan_compiler.h"
#include "panfrost/compiler/pan_nir.h"
#include "panfrost/model/pan_model.h"

#define GPU_ID 0x74021000u
#define ARCH 7

#define TABLE_SET 0
#define TEXTURE_BINDING 0
#define SAMPLER_BINDING 1

#define VIEWPORT_SCALE_OFFSET 0
#define VIEWPORT_OFFSET_OFFSET 12
#define VIEWPORT_SIZE 24

static const struct spirv_capabilities capabilities = {
   .DemoteToHelperInvocation = true,
   .DerivativeControl = true,
   .DrawParameters = true,
   .Float16 = true,
   .Int64 = true,
   .Matrix = true,
   .PhysicalStorageBufferAddresses = true,
   .RuntimeDescriptorArray = true,
   .SampledImageArrayDynamicIndexing = true,
   .SampledImageArrayNonUniformIndexing = true,
   .Shader = true,
   .ShaderNonUniform = true,
};

struct table_use {
   unsigned count;
   bool dynamic;
};

struct shader {
   const char *name;
   mesa_shader_stage stage;
   nir_shader *nir;
   unsigned root_size;
   struct table_use textures;
   struct table_use samplers;
   struct pan_shader_info info;
   struct util_dynarray code;
};

static _Noreturn void PRINTFLIKE(2, 3)
fail(const char *name, const char *format, ...)
{
   va_list args;
   fprintf(stderr, "glassdeck-shaderc: %s: ", name);
   va_start(args, format);
   vfprintf(stderr, format, args);
   va_end(args);
   fputc('\n', stderr);
   exit(1);
}

static void
on_spirv_message(void *name, enum nir_spirv_debug_level level,
                 size_t spirv_offset, const char *message)
{
   if (level >= NIR_SPIRV_DEBUG_LEVEL_WARNING)
      fail(name, "SPIR-V at byte %zu: %s", spirv_offset, message);
}

static uint32_t *
read_words(const char *path, size_t *count)
{
   FILE *file = fopen(path, "rb");
   if (!file)
      fail(path, "can't open it");
   if (fseek(file, 0, SEEK_END))
      fail(path, "can't seek in it");
   long size = ftell(file);
   if (size < 20 || size % 4)
      fail(path, "%ld bytes isn't a SPIR-V module", size);
   rewind(file);

   uint32_t *words = malloc(size);
   if (!words || fread(words, 1, size, file) != (size_t)size)
      fail(path, "can't read it");
   fclose(file);
   if (words[0] != SpvMagicNumber)
      fail(path, "it isn't little-endian SPIR-V");
   *count = size / 4;
   return words;
}

/* A Sampler2D: its binding picks its texture, and they all share sampler 0. */
static bool
is_combined(const nir_variable *var)
{
   const struct glsl_type *type = glsl_without_array(var->type);
   return glsl_type_is_sampler(type) && !glsl_type_is_bare_sampler(type);
}

static void
check_resources(const struct shader *shader)
{
   bool combined = false, separate = false;

   nir_foreach_variable_in_shader(var, shader->nir) {
      const char *name = var->name ? var->name : "(unnamed)";

      switch (var->data.mode) {
      case nir_var_shader_in:
         if (shader->stage == MESA_SHADER_VERTEX)
            fail(shader->name, "vertex input '%s': load vertices through a root pointer", name);
         break;

      case nir_var_shader_out:
         if (shader->stage == MESA_SHADER_FRAGMENT &&
             (var->data.location != FRAG_RESULT_DATA0 || var->data.index))
            fail(shader->name, "output '%s': only one colour output, at location 0, is supported", name);
         break;

      case nir_var_uniform: {
         if (is_combined(var)) {
            if (glsl_type_is_array(var->type))
               fail(shader->name, "'%s' is an array of combined textures and samplers", name);
            if (var->data.descriptor_set != TABLE_SET)
               fail(shader->name, "'%s' is in set %u, not %u", name, var->data.descriptor_set, TABLE_SET);
            combined = true;
            break;
         }
         separate = true;

         const struct glsl_type *type = glsl_without_array(var->type);
         bool texture = glsl_type_is_texture(type);
         unsigned binding = texture ? TEXTURE_BINDING : SAMPLER_BINDING;
         if (!texture && !glsl_type_is_bare_sampler(type))
            fail(shader->name, "'%s' is neither a texture nor a sampler", name);
         if (var->data.descriptor_set != TABLE_SET || var->data.binding != binding)
            fail(shader->name, "'%s' is at set %u, binding %u: %s must be at set %u, binding %u", name,
                 var->data.descriptor_set, var->data.binding, texture ? "textures" : "samplers",
                 TABLE_SET, binding);
         break;
      }

      case nir_var_mem_push_const:
      case nir_var_system_value:
      case nir_var_shader_temp:
         break;

      default:
         fail(shader->name, "'%s' is an unsupported kind of variable: use the root or a pointer", name);
      }
   }

   /* Both kinds pick from the same texture table. */
   if (combined && separate)
      fail(shader->name, "combined textures and samplers can't be used with separate ones");
}

static bool
check_buffer(nir_builder *b, nir_intrinsic_instr *intr, void *data)
{
   const struct shader *shader = data;
   if (intr->intrinsic == nir_intrinsic_vulkan_resource_index)
      fail(shader->name, "set %u, binding %u is a uniform or storage buffer: use the root or a pointer",
           nir_intrinsic_desc_set(intr), nir_intrinsic_binding(intr));
   return false;
}

static struct shader
load_shader(const char *path, const char *entry, mesa_shader_stage stage)
{
   const struct spirv_to_nir_options options = {
      .environment = NIR_SPIRV_VULKAN,
      .capabilities = &capabilities,
      .ubo_addr_format = nir_address_format_32bit_index_offset,
      .ssbo_addr_format = nir_address_format_64bit_global_32bit_offset,
      .phys_ssbo_addr_format = nir_address_format_64bit_global,
      .push_const_addr_format = nir_address_format_32bit_offset,
      .shared_addr_format = nir_address_format_32bit_offset,
      .min_ubo_alignment = 16,
      .min_ssbo_alignment = 16,
      .skip_os_break_in_debug_build = true,
      .ignore_replacement = true,
      .debug = {.func = on_spirv_message, .private_data = (void *)path},
   };

   size_t count;
   uint32_t *words = read_words(path, &count);
   nir_shader *nir = spirv_to_nir(words, count, NULL, stage, entry, &options,
                                  pan_get_nir_shader_compiler_options(ARCH, stage, false));
   free(words);
   if (!nir)
      fail(path, "Mesa couldn't read entry point '%s'", entry);
   nir_validate_shader(nir, "after spirv_to_nir");

   struct shader shader = {
      .name = path,
      .stage = stage,
      .nir = nir,
      .root_size = align(nir->num_uniforms, 8),
   };

   NIR_PASS(_, nir, nir_lower_variable_initializers, nir_var_function_temp);
   NIR_PASS(_, nir, nir_lower_returns);
   NIR_PASS(_, nir, nir_inline_functions);
   NIR_PASS(_, nir, nir_opt_copy_prop);
   NIR_PASS(_, nir, nir_opt_constant_folding);
   NIR_PASS(_, nir, nir_opt_deref);
   nir_remove_non_cmat_call_entrypoints(nir);
   NIR_PASS(_, nir, nir_lower_variable_initializers, ~0);
   NIR_PASS(_, nir, nir_split_var_copies);
   NIR_PASS(_, nir, nir_split_per_member_structs);
   NIR_PASS(_, nir, nir_remove_dead_variables,
            nir_var_shader_in | nir_var_shader_out | nir_var_system_value | nir_var_uniform |
               nir_var_image | nir_var_mem_ubo | nir_var_mem_ssbo | nir_var_mem_push_const,
            NULL);
   NIR_PASS(_, nir, nir_propagate_invariant, false);

   check_resources(&shader);
   nir_shader_intrinsics_pass(nir, check_buffer, nir_metadata_all, &shader);
   return shader;
}

static void
preprocess(nir_shader *nir)
{
   NIR_PASS(_, nir, nir_lower_io_vars_to_temporaries, nir_shader_get_entrypoint(nir),
            nir_var_shader_out);
   NIR_PASS(_, nir, nir_lower_global_vars_to_local);
   NIR_PASS(_, nir, nir_split_var_copies);
   NIR_PASS(_, nir, nir_opt_copy_prop_vars);
   NIR_PASS(_, nir, nir_opt_combine_stores, nir_var_all);
   NIR_PASS(_, nir, nir_opt_loop);
   NIR_PASS(_, nir, nir_lower_system_values);
   if (nir->info.stage == MESA_SHADER_FRAGMENT)
      NIR_PASS(_, nir, nir_lower_wpos_center);
   pan_preprocess_nir(nir, ARCH);
}

static unsigned
lower_table_index(nir_builder *b, struct shader *shader, nir_tex_instr *tex,
                  nir_tex_src_type deref_type, nir_tex_src_type offset_type,
                  struct table_use *use)
{
   nir_deref_instr *deref = nir_steal_tex_deref(tex, deref_type);
   if (!deref)
      fail(shader->name, "a texture operation doesn't name its %s",
           deref_type == nir_tex_src_texture_deref ? "texture" : "sampler");

   unsigned index = 0;
   if (deref->deref_type == nir_deref_type_array) {
      if (nir_src_is_const(deref->arr.index)) {
         index = nir_src_as_uint(deref->arr.index);
      } else {
         nir_tex_instr_add_src(tex, offset_type, deref->arr.index.ssa);
         use->dynamic = true;
      }
      deref = nir_deref_instr_parent(deref);
   }
   if (!deref || deref->deref_type != nir_deref_type_var)
      fail(shader->name, "textures and samplers must be used straight from their table");
   if (is_combined(deref->var) && deref_type == nir_tex_src_texture_deref)
      index = deref->var->data.binding;

   use->count = MAX2(use->count, index + 1);
   return index;
}

static bool
lower_texture(nir_builder *b, nir_tex_instr *tex, void *data)
{
   struct shader *shader = data;

   switch (tex->op) {
   case nir_texop_tex:
   case nir_texop_txb:
   case nir_texop_txl:
   case nir_texop_txf:
      break;
   default:
      fail(shader->name, "only Sample, SampleBias, SampleLevel and Load are supported on textures");
   }
   if (tex->sampler_dim != GLSL_SAMPLER_DIM_2D || tex->is_array || tex->is_shadow)
      fail(shader->name, "only plain 2D textures are supported");

   b->cursor = nir_before_instr(&tex->instr);
   tex->texture_index = lower_table_index(b, shader, tex, nir_tex_src_texture_deref,
                                          nir_tex_src_texture_offset, &shader->textures);
   if (nir_tex_instr_need_sampler(tex)) {
      tex->sampler_index = lower_table_index(b, shader, tex, nir_tex_src_sampler_deref,
                                             nir_tex_src_sampler_offset, &shader->samplers);
   } else {
      /* Mesa fetches texels with sampler 0, so it must exist. */
      tex->sampler_index = 0;
      shader->samplers.count = MAX2(shader->samplers.count, 1);
   }
   return true;
}

static bool
check_table_index(nir_builder *b, nir_tex_instr *tex, void *data)
{
   const struct shader *shader = data;
   const struct {
      nir_tex_src_type type;
      bool non_uniform;
   } offsets[] = {
      {nir_tex_src_texture_offset, tex->texture_non_uniform},
      {nir_tex_src_sampler_offset, tex->sampler_non_uniform},
   };

   for (unsigned i = 0; i < ARRAY_SIZE(offsets); i++) {
      int src = nir_tex_instr_src_index(tex, offsets[i].type);
      if (src >= 0 && !offsets[i].non_uniform && nir_src_is_divergent(&tex->src[src].src))
         fail(shader->name, "a texture or sampler index can differ between threads: "
                            "wrap it in NonUniformResourceIndex()");
   }
   return false;
}

static void
lower_resources(struct shader *shader)
{
   nir_shader *nir = shader->nir;

   const nir_opt_access_options access = {.is_vulkan = true};
   NIR_PASS(_, nir, nir_opt_access, &access);

   NIR_PASS(_, nir, nir_shader_tex_pass, lower_texture, nir_metadata_control_flow, shader);
   NIR_PASS(_, nir, nir_opt_dce);

   NIR_PASS(_, nir, nir_split_var_copies);
   NIR_PASS(_, nir, nir_lower_var_copies);
   NIR_PASS(_, nir, nir_lower_memcpy);
   NIR_PASS(_, nir, nir_lower_explicit_io, nir_var_mem_push_const, nir_address_format_32bit_offset);
   NIR_PASS(_, nir, nir_lower_explicit_io, nir_var_mem_global, nir_address_format_64bit_global);

   nir_divergence_analysis(nir);
   nir_shader_tex_pass(nir, check_table_index, nir_metadata_all, shader);

   NIR_PASS(_, nir, nir_opt_non_uniform_access);
   const nir_lower_non_uniform_access_options non_uniform = {
      .types = nir_lower_non_uniform_texture_access | nir_lower_non_uniform_texture_offset_access,
   };
   NIR_PASS(_, nir, nir_lower_non_uniform_access, &non_uniform);

   NIR_PASS(_, nir, nir_lower_global_vars_to_local);
   nir_shader_gather_info(nir, nir_shader_get_entrypoint(nir));

   if (nir->info.writes_memory)
      fail(shader->name, "shaders can't write memory");
   if (nir->constant_data_size)
      fail(shader->name, "it needs %u bytes of constant data", nir->constant_data_size);
}

static unsigned
slot_count(const struct glsl_type *type, bool bindless)
{
   return glsl_count_attribute_slots(type, false);
}

static void
lower_io(nir_shader *nir)
{
   if (nir->info.stage == MESA_SHADER_FRAGMENT)
      nir_assign_io_var_locations(nir, nir_var_shader_in);
   nir_assign_io_var_locations(nir, nir_var_shader_out);

   NIR_PASS(_, nir, nir_lower_var_copies);
   NIR_PASS(_, nir, nir_lower_indirect_derefs_to_if_else_trees,
            nir_var_shader_in | nir_var_shader_out, UINT32_MAX);
   NIR_PASS(_, nir, nir_lower_io, nir_var_shader_in | nir_var_shader_out, slot_count,
            nir_lower_io_use_interpolated_input_intrinsics);
   NIR_PASS(_, nir, nir_opt_constant_folding);
   pan_nir_lower_mediump_io(nir);
   NIR_PASS(_, nir, nir_opt_constant_folding);
}

static void
check_fragment(const struct shader *shader)
{
   const struct shader_info *info = &shader->nir->info;

   if (info->outputs_written != BITFIELD64_BIT(FRAG_RESULT_DATA0))
      fail(shader->name, "it must write exactly one colour, at location 0");
   if (info->outputs_read)
      fail(shader->name, "it can't read the framebuffer");
   if (info->fs.uses_sample_shading)
      fail(shader->name, "it can't run once per sample");
   if ((info->inputs_read & (VARYING_BIT_PRIMITIVE_ID | VARYING_BIT_PNTC | VARYING_BIT_LAYER |
                             VARYING_BIT_VIEWPORT)) ||
       BITSET_TEST(info->system_values_read, SYSTEM_VALUE_PRIMITIVE_ID))
      fail(shader->name, "it can't read the primitive ID, point coordinate, layer or viewport");
}

static void
check_vertex(const struct shader *shader)
{
   const struct shader_info *info = &shader->nir->info;

   if (!(info->outputs_written & VARYING_BIT_POS))
      fail(shader->name, "it doesn't write SV_Position");
   if (info->outputs_written & BITFIELD64_MASK(VARYING_SLOT_VAR0) & ~VARYING_BIT_POS)
      fail(shader->name, "SV_Position is the only built-in output it can write");
   if (BITSET_TEST(info->system_values_read, SYSTEM_VALUE_DRAW_ID))
      fail(shader->name, "it can't read the draw index");
}

static void
check_varyings(const struct shader *vertex, const struct pan_varying_layout *written,
               const struct shader *fragment)
{
   struct pan_varying_layout read;
   pan_varying_collect_formats(&read, fragment->nir, ARCH);

   for (unsigned i = 0; i < read.count; i++) {
      const struct pan_varying_slot *in = pan_varying_layout_slot_at(&read, i);
      if (!in || in->location < VARYING_SLOT_VAR0)
         continue;

      const struct pan_varying_slot *out = pan_varying_layout_find_slot(written, in->location);
      if (!out || out->ncomps < in->ncomps)
         fail(fragment->name, "it reads more of location %u than %s writes",
              in->location - VARYING_SLOT_VAR0, vertex->name);
   }
}

static bool
lower_system_value(nir_builder *b, nir_intrinsic_instr *intr, void *data)
{
   const struct shader *shader = data;
   b->cursor = nir_before_instr(&intr->instr);

   nir_def *value;
   switch (intr->intrinsic) {
   case nir_intrinsic_load_viewport_scale:
      value = nir_load_push_constant(b, 3, 32, nir_imm_int(b, shader->root_size + VIEWPORT_SCALE_OFFSET));
      break;
   case nir_intrinsic_load_viewport_offset:
      value = nir_load_push_constant(b, 3, 32, nir_imm_int(b, shader->root_size + VIEWPORT_OFFSET_OFFSET));
      break;
   case nir_intrinsic_load_first_vertex:
   case nir_intrinsic_load_base_instance:
   case nir_intrinsic_load_raw_vertex_offset:
      value = nir_imm_int(b, 0);
      break;
   default:
      return false;
   }

   nir_def_replace(&intr->def, value);
   return true;
}

static void
fold_push_offsets(nir_shader *nir)
{
   const nir_opt_peephole_select_options select = {.limit = 64, .expensive_alu_ok = true};
   bool progress;
   do {
      progress = false;
      NIR_PASS(progress, nir, nir_opt_copy_prop);
      NIR_PASS(progress, nir, nir_opt_remove_phis);
      NIR_PASS(progress, nir, nir_opt_dce);
      NIR_PASS(progress, nir, nir_opt_dead_cf);
      NIR_PASS(progress, nir, nir_opt_cse);
      NIR_PASS(progress, nir, nir_opt_peephole_select, &select);
      NIR_PASS(progress, nir, nir_opt_algebraic);
      NIR_PASS(progress, nir, nir_opt_constant_folding);
   } while (progress);
}

static bool
lower_push_load(nir_builder *b, nir_intrinsic_instr *intr, void *data)
{
   const struct shader *shader = data;
   if (intr->intrinsic != nir_intrinsic_load_push_constant)
      return false;
   if (!nir_src_is_const(intr->src[0]))
      fail(shader->name, "the root can't be indexed dynamically: move the array behind a pointer");

   b->cursor = nir_before_instr(&intr->instr);
   unsigned offset = nir_intrinsic_base(intr) + nir_src_as_uint(intr->src[0]);
   nir_src_rewrite(&intr->src[0], nir_imm_int(b, offset));
   nir_intrinsic_set_base(intr, 0);
   nir_intrinsic_set_range(intr, 0);
   return true;
}

static void
compile(struct shader *shader, const struct pan_varying_layout *layout, uint32_t noperspective)
{
   nir_shader *nir = shader->nir;
   unsigned push_size = shader->root_size;
   if (shader->stage == MESA_SHADER_VERTEX)
      push_size += VIEWPORT_SIZE;
   if (push_size > PAN_MAX_PUSH * 4)
      fail(shader->name, "%u bytes of push uniforms, but only %u fit", push_size, PAN_MAX_PUSH * 4);

   struct pan_compile_inputs inputs = {
      .arch = ARCH,
      .model = pan_get_model(GPU_ID, 0, 1, 0),
      .varying_layout = layout,
      .fau.reserved = push_size / 4,
   };
   if (!inputs.model)
      fail(shader->name, "this Mesa doesn't know GPU %#x", GPU_ID);

   pan_postprocess_nir(nir, &inputs, &shader->info);
   NIR_PASS(_, nir, nir_inline_sysval, nir_intrinsic_load_noperspective_varyings_pan, noperspective);
   NIR_PASS(_, nir, nir_shader_intrinsics_pass, lower_system_value, nir_metadata_control_flow, shader);
   fold_push_offsets(nir);
   NIR_PASS(_, nir, nir_shader_intrinsics_pass, lower_push_load, nir_metadata_control_flow, shader);

   util_dynarray_init(&shader->code, NULL);
   pan_shader_compile(nir, &inputs, &shader->code, &shader->info);

   const struct pan_shader_info *info = &shader->info;
   if (!shader->code.size)
      fail(shader->name, "it compiled to nothing");
   if (info->fau.count != push_size / 4)
      fail(shader->name, "Mesa added its own push uniforms");
   if (info->attribute_count || info->ubo_count || info->images_used)
      fail(shader->name, "it needs attributes, uniform buffers or images");
   if (info->writes_global || info->wls_size)
      fail(shader->name, "it writes memory");
   if (shader->stage == MESA_SHADER_VERTEX && !info->vs.idvs)
      fail(shader->name, "it can't run as an indexed vertex job");
}

static FILE *
create_file(const char *prefix, const char *suffix, char **path)
{
   if (asprintf(path, "%s%s", prefix, suffix) < 0)
      fail(prefix, "out of memory");
   FILE *file = fopen(*path, "wb");
   if (!file)
      fail(*path, "can't create it");
   return file;
}

static void
finish_file(FILE *file, char *path)
{
   bool failed = ferror(file);
   failed |= fclose(file) != 0;
   if (failed)
      fail(path, "can't write it");
   free(path);
}

static void
write_code(const struct shader *shader, const char *prefix, const char *suffix)
{
   char *path;
   FILE *file = create_file(prefix, suffix, &path);
   fwrite(shader->code.data, 1, shader->code.size, file);
   finish_file(file, path);
}

static void
disassemble(FILE *file, const struct shader *shader, const char *title, unsigned start, unsigned end)
{
   fprintf(file, "== %s ==\n", title);
   pan_disassemble(file, (const uint8_t *)shader->code.data + start, end - start, GPU_ID, false);
   fputc('\n', file);
}

static void
write_disassembly(const struct shader *vertex, const struct shader *fragment, const char *prefix)
{
   char *path;
   FILE *file = create_file(prefix, ".asm", &path);
   if (vertex->info.vs.secondary_enable) {
      unsigned varying = vertex->info.vs.secondary_offset;
      disassemble(file, vertex, "vertex: position", 0, varying);
      disassemble(file, vertex, "vertex: varyings", varying, vertex->code.size);
   } else {
      disassemble(file, vertex, "vertex: position", 0, vertex->code.size);
   }
   disassemble(file, fragment, "fragment", 0, fragment->code.size);
   finish_file(file, path);
}

static const char *
boolean(bool value)
{
   return value ? "true" : "false";
}

static const char *
type_name(const char *name, nir_alu_type type)
{
   switch (type) {
   case nir_type_float16:
      return "f16";
   case nir_type_float32:
      return "f32";
   case nir_type_int16:
      return "i16";
   case nir_type_int32:
      return "i32";
   case nir_type_uint16:
      return "u16";
   case nir_type_uint32:
      return "u32";
   default:
      fail(name, "unexpected value type %#x", type);
   }
}

static void
write_registers(FILE *file, unsigned work_registers, uint64_t preload)
{
   fprintf(file, "\"work_registers\": %u, \"preload\": [", work_registers);
   const char *separator = "";
   u_foreach_bit64(i, preload) {
      fprintf(file, "%s%u", separator, (unsigned)i);
      separator = ", ";
   }
   fputc(']', file);
}

static void
write_varyings(FILE *file, const struct shader *shader, const struct pan_varying_layout *written)
{
   const struct pan_varying_layout *layout = &shader->info.varyings.formats;

   fputs("    \"varyings\": [", file);
   for (unsigned i = 0; i < layout->count; i++) {
      const struct pan_varying_slot *slot = pan_varying_layout_slot_at(layout, i);
      fputs(i ? ",\n      " : "\n      ", file);

      if (!slot) {
         fputs("null", file);
      } else if (slot->location == VARYING_SLOT_POS && shader->stage == MESA_SHADER_VERTEX) {
         if (i)
            fail(shader->name, "the position is varying %u, but Mesa's position shader needs it at 0", i);
         fputs("{\"buffer\": \"position\"}", file);
      } else if (slot->location >= VARYING_SLOT_VAR0) {
         const struct pan_varying_slot *memory = pan_varying_layout_find_slot(written, slot->location);
         nir_alu_type type = nir_alu_type_get_base_type(slot->alu_type) |
                             nir_alu_type_get_type_size(memory->alu_type);
         fprintf(file,
                 "{\"buffer\": \"general\", \"location\": %u, \"offset\": %u, \"type\": \"%s\", "
                 "\"components\": %u}",
                 slot->location - VARYING_SLOT_VAR0, memory->offset, type_name(shader->name, type),
                 slot->ncomps);
      } else {
         fail(shader->name, "built-in varying %u needs a descriptor", slot->location);
      }
   }
   fputs(layout->count ? "\n    ]" : "]", file);
}

static void
write_stage(FILE *file, const struct shader *shader, const struct pan_varying_layout *written)
{
   const struct pan_shader_info *info = &shader->info;

   fprintf(file, "    \"code_bytes\": %u,\n    ", shader->code.size);
   write_registers(file, info->work_reg_count, info->preload);
   fprintf(file, ",\n    \"push_uniforms\": %u,\n", DIV_ROUND_UP(info->fau.count, 2));
   fprintf(file, "    \"textures\": {\"count\": %u, \"dynamic\": %s},\n", shader->textures.count,
           boolean(shader->textures.dynamic));
   fprintf(file, "    \"samplers\": {\"count\": %u, \"dynamic\": %s},\n", shader->samplers.count,
           boolean(shader->samplers.dynamic));
   fprintf(file, "    \"tls_bytes\": %u,\n", info->tls_size);
   fprintf(file, "    \"contains_barrier\": %s,\n", boolean(info->contains_barrier));
   write_varyings(file, shader, written);
   fputs(",\n", file);
}

static void
write_message(FILE *file, const struct bifrost_message_preload *message)
{
   const char *type = message->fp16 ? "f16" : "f32";

   if (!message->enabled)
      fputs("null", file);
   else if (message->texture)
      fprintf(file,
              "{\"kind\": \"var_tex\", \"varying\": %u, \"texture\": %u, \"type\": \"%s\", "
              "\"skip\": %s, \"zero_lod\": %s}",
              message->varying_index, message->texture_index, type, boolean(message->skip),
              boolean(message->zero_lod));
   else
      fprintf(file, "{\"kind\": \"ld_var\", \"varying\": %u, \"type\": \"%s\", \"components\": %u}",
              message->varying_index, type, message->num_components);
}

static void
write_info(const struct shader *vertex, const struct shader *fragment, unsigned root_size,
           const char *prefix)
{
   const struct pan_varying_layout *written = &vertex->info.varyings.formats;
   const struct pan_shader_info *vs = &vertex->info;
   const struct pan_shader_info *fs = &fragment->info;

   char *path;
   FILE *file = create_file(prefix, ".json", &path);

   fprintf(file, "{\n  \"gpu_id\": %u,\n", GPU_ID);
   fprintf(file, "  \"root_bytes\": %u,\n", root_size);
   fprintf(file, "  \"viewport_offset\": %u,\n", vertex->root_size);
   fprintf(file, "  \"varying_stride\": %u,\n", written->generic_size_B);

   fputs("  \"vertex\": {\n", file);
   write_stage(file, vertex, written);
   fputs("    \"varying_shader\": ", file);
   if (vs->vs.secondary_enable) {
      fprintf(file, "{\"offset\": %u, ", vs->vs.secondary_offset);
      write_registers(file, vs->vs.secondary_work_reg_count, vs->vs.secondary_preload);
      fputc('}', file);
   } else {
      fputs("null", file);
   }

   fputs("\n  },\n  \"fragment\": {\n", file);
   write_stage(file, fragment, written);
   fprintf(file, "    \"colour_type\": \"%s\",\n",
           type_name(fragment->name, fs->bifrost.blend[0].type));
   fprintf(file, "    \"can_discard\": %s,\n", boolean(fs->fs.can_discard));
   fprintf(file, "    \"can_forward_kill\": %s,\n", boolean(fs->fs.can_fpk));
   fprintf(file, "    \"early_fragment_tests\": %s,\n", boolean(fs->fs.early_fragment_tests));
   fprintf(file, "    \"flat_shading\": %s,\n", boolean(fs->bifrost.uses_flat_shading));
   fprintf(file, "    \"wait_6\": %s,\n    \"wait_7\": %s,\n", boolean(fs->bifrost.wait_6),
           boolean(fs->bifrost.wait_7));
   fputs("    \"messages\": [", file);
   write_message(file, &fs->bifrost.messages[0]);
   fputs(", ", file);
   write_message(file, &fs->bifrost.messages[1]);
   fputs("]\n  }\n}\n", file);

   finish_file(file, path);
}

struct module {
   char *path;
   const char *entry;
};

static struct module
parse_module(const char *option, char *argument)
{
   char *colon = strrchr(argument, ':');
   if (!colon || colon == argument || !colon[1])
      fail(option, "expected FILE:ENTRY, not '%s'", argument);
   *colon = '\0';
   return (struct module){argument, colon + 1};
}

int
main(int argc, char **argv)
{
   static const struct option options[] = {
      {"vertex", required_argument, NULL, 'v'},
      {"fragment", required_argument, NULL, 'f'},
      {"out", required_argument, NULL, 'o'},
      {0},
   };
   struct module vertex_module = {0}, fragment_module = {0};
   const char *prefix = NULL;

   int option;
   while ((option = getopt_long(argc, argv, "", options, NULL)) != -1) {
      switch (option) {
      case 'v':
         vertex_module = parse_module("--vertex", optarg);
         break;
      case 'f':
         fragment_module = parse_module("--fragment", optarg);
         break;
      case 'o':
         prefix = optarg;
         break;
      default:
         return 2;
      }
   }
   if (!vertex_module.path || !fragment_module.path || !prefix || optind != argc) {
      fputs("usage: glassdeck-shaderc --vertex FILE.spv:ENTRY --fragment FILE.spv:ENTRY --out PREFIX\n",
            stderr);
      return 2;
   }

   glsl_type_singleton_init_or_ref();

   struct shader vertex = load_shader(vertex_module.path, vertex_module.entry, MESA_SHADER_VERTEX);
   struct shader fragment =
      load_shader(fragment_module.path, fragment_module.entry, MESA_SHADER_FRAGMENT);
   if (vertex.root_size && fragment.root_size && vertex.root_size != fragment.root_size)
      fail(fragment.name, "its root is %u bytes, but %s's is %u", fragment.root_size, vertex.name,
           vertex.root_size);
   unsigned root_size = MAX2(vertex.root_size, fragment.root_size);
   vertex.root_size = root_size;

   preprocess(vertex.nir);
   preprocess(fragment.nir);
   uint32_t noperspective = pan_nir_collect_noperspective_varyings_fs(fragment.nir);

   lower_resources(&vertex);
   lower_resources(&fragment);
   check_vertex(&vertex);
   check_fragment(&fragment);
   lower_io(vertex.nir);
   lower_io(fragment.nir);

   struct pan_varying_layout layout;
   pan_varying_collect_formats(&layout, vertex.nir, ARCH);
   pan_build_varying_layout_compact(&layout, vertex.nir, ARCH);
   check_varyings(&vertex, &layout, &fragment);

   compile(&vertex, &layout, noperspective);
   compile(&fragment, &layout, noperspective);

   write_code(&vertex, prefix, ".vert.bin");
   write_code(&fragment, prefix, ".frag.bin");
   write_disassembly(&vertex, &fragment, prefix);
   write_info(&vertex, &fragment, root_size, prefix);

   glsl_type_singleton_decref();
   return 0;
}
