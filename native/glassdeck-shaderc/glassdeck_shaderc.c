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
#define RESULTS_POINTER_SIZE 8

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
   /* Words of a fragment shader's push uniforms that its pilot works out */
   unsigned result_words;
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

/* Nothing writes memory while a shader runs. Mesa only reads an array straight from memory, not from
 * a copy on the stack, if it knows that. */
static bool
make_pointers_constant(nir_builder *b, nir_instr *instr, void *data)
{
   const struct shader *shader = data;

   if (instr->type == nir_instr_type_deref) {
      nir_deref_instr *deref = nir_instr_as_deref(instr);
      if (!nir_deref_mode_may_be(deref, nir_var_mem_global))
         return false;
      if (!nir_deref_mode_must_be(deref, nir_var_mem_global))
         fail(shader->name, "a pointer could be to memory or to a variable");
      deref->modes = nir_var_mem_constant;
      /* Slang says how every load is aligned. When that's only its type's own alignment, it just
       * hides which array the load is from. */
      if (deref->deref_type == nir_deref_type_cast && nir_src_as_deref(deref->parent) &&
          glsl_type_is_vector_or_scalar(deref->type) &&
          deref->cast.align_mul == glsl_get_bit_size(deref->type) / 8 && !deref->cast.align_offset)
         deref->cast.align_mul = 0;
      return true;
   }

   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *intr = nir_instr_as_intrinsic(instr);
   switch (intr->intrinsic) {
   case nir_intrinsic_store_deref:
   case nir_intrinsic_copy_deref:
   case nir_intrinsic_memcpy_deref:
   case nir_intrinsic_deref_atomic:
   case nir_intrinsic_deref_atomic_swap:
      if (nir_deref_mode_may_be(nir_src_as_deref(intr->src[0]),
                                nir_var_mem_global | nir_var_mem_constant))
         fail(shader->name, "shaders can't write memory");
      return false;
   default:
      return false;
   }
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
   NIR_PASS(_, nir, nir_shader_instructions_pass, make_pointers_constant, nir_metadata_all, &shader);
   return shader;
}

#define MAX_COPIED_ELEMENTS 256

/* A local array that only ever holds a copy of one in memory */
struct array_copy {
   nir_deref_instr *source;
   nir_block *block;
   unsigned last_store;
   unsigned stored;
   BITSET_DECLARE(elements, MAX_COPIED_ELEMENTS);
};

static bool
add_copied_element(struct array_copy *copy, nir_intrinsic_instr *store, const struct glsl_type *type)
{
   nir_deref_instr *to = nir_src_as_deref(store->src[0]);
   nir_intrinsic_instr *load = nir_src_as_intrinsic(store->src[1]);
   if (!load || load->intrinsic != nir_intrinsic_load_deref ||
       ((nir_intrinsic_access(load) | nir_intrinsic_access(store)) & ACCESS_VOLATILE))
      return false;

   nir_deref_instr *from = nir_src_as_deref(load->src[0]);
   if (!nir_deref_mode_must_be(from, nir_var_mem_constant) ||
       from->deref_type != nir_deref_type_array || !nir_src_is_const(from->arr.index) ||
       !nir_src_is_const(to->arr.index))
      return false;

   nir_deref_instr *source = nir_deref_instr_parent(from);
   uint64_t element = nir_src_as_uint(to->arr.index);
   if (element != nir_src_as_uint(from->arr.index) || element >= glsl_get_length(type) ||
       BITSET_TEST(copy->elements, element) || !glsl_type_is_array(source->type) ||
       glsl_get_length(source->type) != glsl_get_length(type) ||
       glsl_get_bare_type(from->type) != glsl_get_bare_type(to->type))
      return false;

   if (copy->stored && (copy->source != source || copy->block != store->instr.block))
      return false;
   copy->source = source;
   copy->block = store->instr.block;
   copy->last_store = MAX2(copy->last_store, store->instr.index);
   copy->stored++;
   BITSET_SET(copy->elements, element);
   return true;
}

/* The source is worked out before the stores on every path to them, and the stores come before
 * every load on every path to it. So at each load, the source is still the one that was copied. */
static bool
loads_after_copy(const struct array_copy *copy, const nir_intrinsic_instr *load)
{
   nir_block *block = load->instr.block;
   return block == copy->block ? load->instr.index > copy->last_store
                               : nir_block_dominates(copy->block, block);
}

static bool
read_copy_in_place(nir_builder *b, nir_variable *var)
{
   if (!glsl_type_is_array(var->type) || !glsl_type_is_scalar(glsl_get_array_element(var->type)) ||
       glsl_get_length(var->type) > MAX_COPIED_ELEMENTS)
      return false;

   struct array_copy copy = {0};
   struct util_dynarray loads, stores;
   util_dynarray_init(&loads, NULL);
   util_dynarray_init(&stores, NULL);
   bool only_copied = true;

   nir_foreach_block(block, b->impl) {
      nir_foreach_instr(instr, block) {
         if (instr->type != nir_instr_type_deref)
            continue;
         nir_deref_instr *base = nir_instr_as_deref(instr);
         if (base->deref_type != nir_deref_type_var || base->var != var)
            continue;

         nir_foreach_use_including_if(use, &base->def) {
            nir_deref_instr *element = NULL;
            if (!nir_src_is_if(use) && nir_src_use_instr(use)->type == nir_instr_type_deref)
               element = nir_instr_as_deref(nir_src_use_instr(use));
            if (!element || element->deref_type != nir_deref_type_array) {
               only_copied = false;
               continue;
            }

            nir_foreach_use_including_if(access, &element->def) {
               nir_intrinsic_instr *intr = NULL;
               if (!nir_src_is_if(access) &&
                   nir_src_use_instr(access)->type == nir_instr_type_intrinsic)
                  intr = nir_instr_as_intrinsic(nir_src_use_instr(access));

               if (intr && intr->intrinsic == nir_intrinsic_load_deref) {
                  util_dynarray_append(&loads, intr);
               } else if (intr && intr->intrinsic == nir_intrinsic_store_deref &&
                          access == &intr->src[0] && add_copied_element(&copy, intr, var->type)) {
                  util_dynarray_append(&stores, intr);
               } else {
                  only_copied = false;
               }
            }
         }
      }
   }

   unsigned length = glsl_get_length(var->type);
   only_copied &= copy.stored == length;
   util_dynarray_foreach(&loads, nir_intrinsic_instr *, load)
      only_copied = only_copied && loads_after_copy(&copy, *load);

   if (only_copied) {
      util_dynarray_foreach(&loads, nir_intrinsic_instr *, load) {
         nir_deref_instr *element = nir_src_as_deref((*load)->src[0]);
         b->cursor = nir_before_instr(&(*load)->instr);
         /* Memory past the end might not be there, and reading that would be a GPU fault. */
         nir_def *index = nir_umin(b, element->arr.index.ssa,
                                   nir_imm_intN_t(b, length - 1, element->arr.index.ssa->bit_size));
         index = nir_u2uN(b, index, copy.source->def.bit_size);
         nir_def_replace(&(*load)->def, nir_load_deref(b, nir_build_deref_array(b, copy.source, index)));
      }
      util_dynarray_foreach(&stores, nir_intrinsic_instr *, store)
         nir_instr_remove(&(*store)->instr);
   }

   util_dynarray_fini(&loads);
   util_dynarray_fini(&stores);
   return only_copied;
}

/* Reads arrays straight from memory, not from copies of them. A shader that indexes its inputs in a
 * loop would otherwise copy them all onto every pixel's stack first. nir_opt_find_array_copies
 * does this for variables, but not for pointers. */
static bool
read_copies_in_place(nir_shader *nir)
{
   bool progress = false;
   nir_foreach_function_impl(impl, nir) {
      nir_metadata_require(impl, nir_metadata_control_flow | nir_metadata_instr_index);
      nir_builder b = nir_builder_create(impl);
      bool changed = false;
      nir_foreach_function_temp_variable(var, impl)
         changed |= read_copy_in_place(&b, var);
      progress |= nir_progress(changed, impl, nir_metadata_control_flow);
   }
   return progress;
}

static nir_def *
decided_condition(nir_builder *b, nir_def *def, nir_block *block)
{
   if (def->bit_size != 1 || def->num_components != 1)
      return NULL;
   nir_foreach_use_including_if(use, def) {
      if (!nir_src_is_if(use))
         continue;
      nir_if *nif = nir_src_use_if(use);
      if (nir_block_dominates(nir_if_first_then_block(nif), block))
         return nir_imm_true(b);
      if (nir_block_dominates(nir_if_first_else_block(nif), block))
         return nir_imm_false(b);
   }
   return NULL;
}

/* Slang compiles continue to a one-case switch, so a loop carries a "left the loop" flag that is
 * always false on its back edge. Only nir_opt_if proves it, which Bifrost skips on G52, and an
 * unproved flag hides the loop's pass count from Mesa's unroller. */
static bool
fold_back_edge_conditions(nir_shader *nir)
{
   bool progress = false;
   nir_foreach_function_impl(impl, nir) {
      nir_metadata_require(impl, nir_metadata_control_flow);
      nir_builder b = nir_builder_at(nir_before_impl(impl));
      bool changed = false;
      nir_foreach_block(block, impl) {
         nir_cf_node *parent = block->cf_node.parent;
         if (parent->type != nir_cf_node_loop || block != nir_loop_first_block(nir_cf_node_as_loop(parent)))
            continue;
         nir_foreach_phi(phi, block) {
            nir_foreach_phi_src(src, phi) {
               if (!nir_block_dominates(block, src->pred))
                  continue;
               nir_def *value = decided_condition(&b, src->src.ssa, src->pred);
               if (value) {
                  nir_src_rewrite(&src->src, value);
                  changed = true;
               }
            }
         }
      }
      progress |= nir_progress(changed, impl, nir_metadata_control_flow);
   }
   return progress;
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
   NIR_PASS(_, nir, nir_opt_deref);
   NIR_PASS(_, nir, read_copies_in_place);
   pan_preprocess_nir(nir, ARCH);
   NIR_PASS(_, nir, fold_back_edge_conditions);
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
   NIR_PASS(_, nir, nir_lower_explicit_io, nir_var_mem_constant, nir_address_format_64bit_global);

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

/* A pilot with fewer instructions than this isn't worth a job of its own. */
#define MIN_PILOT_INSTRS 16

/* The results come after the root and viewport, which the vertex shader reads from the same block. */
static unsigned
results_offset(const struct shader *shader)
{
   return shader->root_size + VIEWPORT_SIZE;
}

/* Every result is whole words. */
static unsigned
result_words(const nir_def *def)
{
   return DIV_ROUND_UP(def->bit_size * def->num_components, 32);
}

static void
result_size(nir_def *def, unsigned *size, unsigned *align, nir_preamble_class *class)
{
   *size = result_words(def);
   *align = 1;
   *class = nir_preamble_class_general;
}

/* Roughly how long each takes, next to a simple calculation */
static float
pilot_instr_cost(nir_instr *instr, const void *data)
{
   if (instr->type == nir_instr_type_intrinsic) {
      nir_intrinsic_op op = nir_instr_as_intrinsic(instr)->intrinsic;
      return op == nir_intrinsic_load_global_constant ? 8.0 : 0.0;
   }
   if (instr->type != nir_instr_type_alu)
      return 0.0;

   const nir_alu_instr *alu = nir_instr_as_alu(instr);
   switch (alu->op) {
   case nir_op_mov:
   case nir_op_vec2:
   case nir_op_vec3:
   case nir_op_vec4:
      return 0.0;
   case nir_op_fsin:
   case nir_op_fcos:
   case nir_op_fexp2:
   case nir_op_flog2:
   case nir_op_fpow:
      return 8.0 * alu->def.num_components;
   case nir_op_frcp:
   case nir_op_frsq:
   case nir_op_fsqrt:
   case nir_op_fdiv:
      return 4.0 * alu->def.num_components;
   default:
      return alu->def.num_components;
   }
}

static float
pilot_rewrite_cost(nir_def *def, const void *data)
{
   return 0.5;
}

/* Booleans have no size in memory. */
static bool
keep_in_fragment(const nir_instr *instr, const void *data)
{
   const nir_def *def = nir_instr_def((nir_instr *)instr);
   return def && def->bit_size == 1;
}

static bool
lower_result_load(nir_builder *b, nir_intrinsic_instr *intr, void *data)
{
   const struct shader *fragment = data;
   if (intr->intrinsic != nir_intrinsic_load_preamble)
      return false;

   b->cursor = nir_before_instr(&intr->instr);
   unsigned start = results_offset(fragment) + nir_intrinsic_base(intr) * 4;
   nir_def *words[NIR_MAX_VEC_COMPONENTS];
   for (unsigned i = 0; i < result_words(&intr->def); i++)
      words[i] = nir_load_push_constant(b, 1, 32, nir_imm_int(b, start + i * 4), .range = 4);
   nir_def *all = nir_vec(b, words, result_words(&intr->def));
   nir_def_replace(&intr->def, nir_extract_bits(b, &all, 1, 0, intr->def.num_components,
                                                intr->def.bit_size));
   return true;
}

/* The pilot's own push uniforms are the root, then where its results go. */
static bool
lower_result_store(nir_builder *b, nir_intrinsic_instr *intr, void *data)
{
   const struct shader *pilot = data;
   if (intr->intrinsic != nir_intrinsic_store_preamble)
      return false;

   b->cursor = nir_before_instr(&intr->instr);
   nir_def *value = intr->src[0].ssa;
   unsigned count = result_words(value);
   unsigned bits = value->bit_size * value->num_components;
   if (bits % 32) {
      nir_def *parts[NIR_MAX_VEC_COMPONENTS];
      unsigned padded = count * 32 / value->bit_size;
      for (unsigned i = 0; i < padded; i++)
         parts[i] = i < value->num_components ? nir_channel(b, value, i)
                                              : nir_imm_intN_t(b, 0, value->bit_size);
      value = nir_vec(b, parts, padded);
   }
   nir_def *words = nir_extract_bits(b, &value, 1, 0, count, 32);
   nir_def *results = nir_pack_64_2x32(
      b, nir_load_push_constant(b, 2, 32, nir_imm_int(b, pilot->root_size), .range = 8));
   for (unsigned i = 0; i < count; i++) {
      nir_def *to = nir_iadd_imm(b, results, (nir_intrinsic_base(intr) + i) * 4);
      nir_store_global(b, nir_channel(b, words, i), to, .align_mul = 4);
   }
   nir_instr_remove(&intr->instr);
   return true;
}

/* Moves what's the same for a whole draw out of `fragment` and into a compute shader that runs once
 * before it, as ARM's compiler does. False if there's too little to be worth it, or it would read a
 * texture: a pilot isn't given any, and Mesa doesn't count SPIR-V's textures in its info. */
static bool
split_pilot(struct shader *fragment, struct shader *pilot)
{
   const nir_opt_preamble_options options = {
      .def_size = result_size,
      .instr_cost_cb = pilot_instr_cost,
      .rewrite_cost_cb = pilot_rewrite_cost,
      .avoid_instr_cb = keep_in_fragment,
      .preamble_storage_size = {
         [nir_preamble_class_general] = PAN_MAX_PUSH - results_offset(fragment) / 4,
      },
   };
   nir_shader *split = nir_shader_clone(NULL, fragment->nir);
   NIR_PASS(_, split, nir_opt_copy_prop);
   NIR_PASS(_, split, nir_opt_dce);
   unsigned sizes[nir_preamble_num_classes] = {0};
   nir_opt_preamble(split, &options, sizes);

   unsigned instrs = 0;
   bool reads_texture = false;
   nir_function *preamble = nir_shader_get_entrypoint(split)->preamble;
   if (preamble) {
      nir_foreach_block(block, preamble->impl) {
         nir_foreach_instr(instr, block) {
            instrs += instr->type != nir_instr_type_load_const;
            reads_texture |= instr->type == nir_instr_type_tex;
         }
      }
   }
   if (instrs < MIN_PILOT_INSTRS || reads_texture) {
      ralloc_free(split);
      return false;
   }

   nir_shader *nir = nir_shader_clone(NULL, split);
   nir_function_impl *main = nir_shader_get_entrypoint(nir);
   preamble = main->preamble;
   main->preamble = NULL;
   main->function->is_entrypoint = false;
   preamble->is_preamble = false;
   preamble->is_entrypoint = true;
   nir_remove_non_entrypoints(nir);
   nir_foreach_variable_in_shader_safe(var, nir)
      exec_node_remove(&var->node);
   nir->info = (struct shader_info){
      .stage = MESA_SHADER_COMPUTE,
      .name = nir->info.name,
      .prev_stage = MESA_SHADER_NONE,
      .next_stage = MESA_SHADER_NONE,
      .max_subgroup_size = nir->info.max_subgroup_size,
      .min_subgroup_size = nir->info.min_subgroup_size,
      /* So calculations give the same results as they would in the fragment shader */
      .float_controls_execution_mode = nir->info.float_controls_execution_mode,
      .workgroup_size = {1, 1, 1},
   };
   nir->options = pan_get_nir_shader_compiler_options(ARCH, MESA_SHADER_COMPUTE, false);
   *pilot = (struct shader){
      .name = fragment->name,
      .stage = MESA_SHADER_COMPUTE,
      .nir = nir,
      .root_size = fragment->root_size,
   };
   NIR_PASS(_, nir, nir_shader_intrinsics_pass, lower_result_store, nir_metadata_control_flow, pilot);
   nir_shader_gather_info(nir, nir_shader_get_entrypoint(nir));

   main = nir_shader_get_entrypoint(split);
   exec_node_remove(&main->preamble->node);
   main->preamble = NULL;
   ralloc_free(fragment->nir);
   fragment->nir = split;
   fragment->result_words = align(sizes[nir_preamble_class_general], 2);
   NIR_PASS(_, split, nir_shader_intrinsics_pass, lower_result_load, nir_metadata_control_flow, fragment);
   NIR_PASS(_, split, nir_opt_copy_prop);
   NIR_PASS(_, split, nir_opt_dce);
   return true;
}

/* What --aligned-pointers promises. crates/murrine's Frame places everything at this alignment. */
#define POINTER_ALIGN 64

/* Mesa can only sink load_global, not load_global_constant, so loads stayed before any early return.
 * Knowing the alignment also lets it load up to 4 words at once. */
static bool
free_pointer_load(nir_builder *b, nir_intrinsic_instr *intr, void *data)
{
   if (intr->intrinsic != nir_intrinsic_load_global_constant)
      return false;

   uint64_t offset = 0;
   nir_scalar address = nir_get_scalar(intr->src[0].ssa, 0);
   while (nir_scalar_is_alu(address) && nir_scalar_alu_op(address) == nir_op_iadd) {
      nir_scalar left = nir_scalar_chase_alu_src(address, 0);
      nir_scalar right = nir_scalar_chase_alu_src(address, 1);
      if (!nir_scalar_is_const(right))
         break;
      offset += nir_scalar_as_uint(right);
      address = left;
   }
   if (nir_scalar_is_intrinsic(address) &&
       nir_scalar_intrinsic_op(address) == nir_intrinsic_load_push_constant)
      nir_intrinsic_set_align(intr, POINTER_ALIGN, offset % POINTER_ALIGN);

   /* They have the same sources and indices. */
   intr->intrinsic = nir_intrinsic_load_global;
   nir_intrinsic_set_access(intr, nir_intrinsic_access(intr) | ACCESS_NON_WRITEABLE | ACCESS_CAN_REORDER);
   return true;
}

static void
compile(struct shader *shader, const struct pan_varying_layout *layout, uint32_t noperspective)
{
   nir_shader *nir = shader->nir;
   bool is_pilot = shader->stage == MESA_SHADER_COMPUTE;
   unsigned push_size = shader->root_size;
   if (shader->stage == MESA_SHADER_VERTEX)
      push_size += VIEWPORT_SIZE;
   else if (is_pilot)
      push_size += RESULTS_POINTER_SIZE;
   else if (shader->result_words)
      push_size = results_offset(shader) + shader->result_words * 4;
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
   if (info->writes_global != is_pilot || info->wls_size)
      fail(shader->name, is_pilot ? "its pilot must only write its results" : "it writes memory");
   if (is_pilot && (info->tls_size || info->contains_barrier))
      fail(shader->name, "its pilot needs a stack or a barrier");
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

/* What Mesa's disassembler says about a jump to its own clause */
#define INFINITE_LOOP "likely an infinite loop"

/* Such a jump would hang the GPU, so nothing else is written. */
static void
refuse_infinite_loops(const char *name, const char *path)
{
   FILE *file = fopen(path, "rb");
   if (!file)
      fail(path, "can't read it back");
   char line[1024];
   bool found = false;
   while (fgets(line, sizeof(line), file))
      found |= strstr(line, INFINITE_LOOP) != NULL;
   bool failed = ferror(file);
   fclose(file);
   if (failed)
      fail(path, "can't read it back");
   if (found) {
      remove(path);
      fail(name, "its code jumps to its own clause, which would hang the GPU");
   }
}

static void
write_disassembly(const struct shader *vertex, const struct shader *fragment, const struct shader *pilot,
                  const char *prefix)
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
   if (pilot)
      disassemble(file, pilot, "pilot", 0, pilot->code.size);
   char *written = strdup(path);
   if (!written)
      fail(prefix, "out of memory");
   finish_file(file, path);
   refuse_infinite_loops(fragment->name, written);
   free(written);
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
write_info(const struct shader *vertex, const struct shader *fragment, const struct shader *pilot,
           unsigned root_size, const char *prefix)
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
   fputs("]\n  }", file);
   if (pilot) {
      fprintf(file, ",\n  \"pilot\": {\"code_bytes\": %u, ", (unsigned)pilot->code.size);
      write_registers(file, pilot->info.work_reg_count, pilot->info.preload);
      fprintf(file, ", \"push_uniforms\": %u, \"results_offset\": %u, \"result_words\": %u}",
              DIV_ROUND_UP(pilot->info.fau.count, 2), results_offset(fragment), fragment->result_words);
   }
   fputs("\n}\n", file);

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
      {"pilot", no_argument, NULL, 'p'},
      {"aligned-pointers", no_argument, NULL, 'a'},
      {0},
   };
   bool want_pilot = false, aligned_pointers = false;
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
      case 'p':
         want_pilot = true;
         break;
      case 'a':
         aligned_pointers = true;
         break;
      default:
         return 2;
      }
   }
   if (!vertex_module.path || !fragment_module.path || !prefix || optind != argc) {
      fputs("usage: glassdeck-shaderc --vertex FILE.spv:ENTRY --fragment FILE.spv:ENTRY --out PREFIX [--pilot] "
            "[--aligned-pointers]\n",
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

   /* Both stages read one block, so neither's results can start before the whole root and viewport. */
   fragment.root_size = root_size;
   struct shader pilot_shader;
   struct shader *pilot = want_pilot && split_pilot(&fragment, &pilot_shader) ? &pilot_shader : NULL;

   if (aligned_pointers) {
      NIR_PASS(_, fragment.nir, nir_shader_intrinsics_pass, free_pointer_load, nir_metadata_all, NULL);
      if (pilot)
         NIR_PASS(_, pilot->nir, nir_shader_intrinsics_pass, free_pointer_load, nir_metadata_all, NULL);
   }

   compile(&vertex, &layout, noperspective);
   compile(&fragment, &layout, noperspective);
   if (pilot)
      compile(pilot, NULL, 0);

   write_disassembly(&vertex, &fragment, pilot, prefix);
   write_code(&vertex, prefix, ".vert.bin");
   write_code(&fragment, prefix, ".frag.bin");
   if (pilot)
      write_code(pilot, prefix, ".pilot.bin");
   write_info(&vertex, &fragment, pilot, root_size, prefix);

   glsl_type_singleton_decref();
   return 0;
}
