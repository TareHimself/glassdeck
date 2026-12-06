# What glassdeck-shaderc writes, and the ABI

This is the contract between glassdeck-shaderc and Murrine. `write_info` in `glassdeck_shaderc.c` writes the JSON, and `crates/murrine/src/program.rs` reads it. Change both together, and this page with them.

## Output

| File | Contents |
|---|---|
| `NAME.vert.bin` | The position shader at 0, then the varying shader at `varying_shader.offset` |
| `NAME.frag.bin` | The fragment shader |
| `NAME.json` | What the driver needs, below |
| `NAME.asm` | Mesa's disassembly, for reading only |

JSON numbers are decimal and sizes are in bytes, except `push_uniforms` (64-bit slots). Every key is always present.

| Key | Meaning |
|---|---|
| `gpu_id` | The raw GPU_ID this was compiled for |
| `root_bytes` | The root's size, rounded up to 8 |
| `viewport_offset` | Where the viewport goes in the push uniforms |
| `varying_stride` | Bytes of general varyings per vertex |
| `vertex`, `fragment` | One object per stage |

In both stages:

| Key | Meaning |
|---|---|
| `code_bytes` | The `.bin` file's size |
| `work_registers` | 32 or fewer means 32 per thread, otherwise 64 |
| `preload` | Registers that hold a value at the start |
| `push_uniforms` | 64-bit slots of push uniforms, for `Preload.Uniform count` |
| `textures`, `samplers` | `count` is how many table entries its constant indices need, plus entry 0 if a dynamic index is used. `dynamic` means it also uses indices only known at run time |
| `tls_bytes` | Thread-local stack the stage needs |
| `contains_barrier` | `Shader contains barrier`. Implicit derivatives set it too |
| `varyings` | Varying descriptors in order. `null` is an unused one. `buffer` is `position` or `general`, and a general one also has `location`, `offset`, `type` (`f`, `i` or `u`, then 16 or 32) and `components` |

Vertex only: `varying_shader` is `null`, or has its own `offset`, `work_registers` and `preload`.

Fragment only:

| Key | Meaning |
|---|---|
| `colour_type` | The blend descriptor's register format |
| `can_discard` | Set `Shader modifies coverage` |
| `can_forward_kill` | The shader allows `Allow forward pixel to kill`, but blending may not |
| `early_fragment_tests` | The shader needs early fragment tests |
| `flat_shading` | It reads flat varyings, so the provoking vertex matters |
| `wait_6`, `wait_7` | `Shader wait dependency 6` and `7` |
| `messages` | The RSD's two `Message Preload`s: `null`, `ld_var` (`varying`, `type`, `components`) or `var_tex` (`varying`, `texture`, `type`, `skip`, `zero_lod`) |

## The ABI

How sure we are of each part:

- **[asm]**: seen in our disassembly.
- **[Mesa]**: read in Mesa 26.3.1's source: PanVK (its Vulkan driver), the compiler, `pan_shader.h` or `v7.xml`.
- **[ours]**: our choice, made by this tool.
- **[inferred]**: not shown by any of those.

`murrine` follows this to draw `triangle`, `textured` and `widgets` on the keyboard, with every pixel checked. That doesn't test anything those three don't use.

### Push uniforms

Both stages can use one block, through `Push uniforms` in both `Draw`s:

```text
0                  the root, as Slang's scalar layout packs it
viewport_offset    f32 scale[3]   = width/2, height/2, max_z - min_z
        + 12       f32 offset[3]  = x + width/2, y + height/2, min_z
```

- The order is **[ours]**. The reads are **[asm]**: `uN.w0` and `uN.w1` are the words at byte `8N` and `8N + 4`. `triangle` reads the pointer from `u0`, the tint from `u1` and `u2`, and the viewport from `u3` to `u5`.
- The viewport formulas are **[Mesa]**, and the vertex shader applies them. A clip-space y of -1 is the top, as in Vulkan. With no depth buffer, use min z 0 and max z 1 **[inferred]**.
- Only the vertex stage reads the viewport, so `push_uniforms` differs between stages. The compiler adds no push uniforms of its own, and the tool checks this **[ours]**.
- PanVK aligns the block to 8 bytes **[Mesa]**. The most Mesa uses is 64 slots (512 bytes), so with the viewport a root can be 488 bytes **[Mesa]**.

### Pointers

Slang's `T*` in the root works all the way to the machine code. The shader builds a 64-bit address with the carry, and uses a plain `LOAD` with no descriptor or bounds check **[asm]**. So a bad pointer, index or offset is a bad GPU access.

- `T*` indices are signed and 32-bit, and are sign-extended **[asm]**.
- Scalar layout puts fields at their natural alignment, so a `float4` only needs 4 bytes. `triangle`'s `Vertex` is 24 bytes: `position` at 0 and `color` at 8 **[asm]**.
- On v7, Mesa splits a load that isn't known to be aligned to its size, rounded up to a power of two **[Mesa]**. These fields are only known to be 4-byte aligned **[inferred]**, so each one is loaded one 32-bit word at a time: 4 loads for `color`, and 2 for `position` **[asm]**. Measure this on the keyboard before choosing data layouts.
- With `loadAligned<16>(&p->field)`, a `float4` is one `LOAD.i128`, and a `float2` one `LOAD.i64` **[asm]**. That address must then be a multiple of 16. `widgets` loads this way.

### Draw

Use an indexed vertex (IDVS) job. Its `Vertex Draw` uses the vertex RSD, and its `Fragment Draw` uses the fragment RSD **[Mesa]**. If `varying_shader` isn't `null`, set `Primitive.Secondary shader` **[Mesa]**.

- **Vertex IDs:** the shader gets the raw ID in `r61` **[asm]**, and the tool treats first vertex, vertex offset and base instance as 0 **[ours]**. So draw from vertex 0 and instance 0, with `Offset start` 0, and put any other start in the root. `SV_VertexID` is then 0, 1, 2 and so on **[inferred]**.
- **One instance:** `Instance size` is 1 **[Mesa]**. Instancing needs padded vertex counts, so don't use it yet.
- **Thread storage:** PanVK always sets `Thread Storage`, even when no stage needs a stack **[Mesa]**. Size it for the larger `tls_bytes`.
- **Clipping:** set `Viewport`'s scissor to the area you draw. PanVK also sets its min and max z **[Mesa]**.

### Attributes, uniform buffers and varyings

There are no attribute or uniform buffer descriptors: both counts are 0 (the tool checks). Varyings need both descriptors and buffers.

Each stage has its own `Attribute` array in `Varyings`, with one entry per `varyings` item. They share one array of `Attribute Buffer`s **[Mesa]**:

| Buffer (PanVK's order) | Stride | Size |
|---|---|---|
| 0: general | `varying_stride` | stride × vertices |
| 1: position | 16 | 16 × vertices |
| then an all-zero entry | | Stops the GPU reading past the end |

- **Memory:** it's written by the GPU, and PanVK aligns it to 64 bytes. Set `Fragment Draw`'s `Position` to buffer 1's address **[Mesa]**. With indices, "vertices" is the highest index + 1 **[inferred]**.
- **Descriptors:** set `Offset enable` to false. A general varying uses buffer 0, its `offset`, and a format matching its `type` and `components` (such as `RGBA32F`). Position uses buffer 1, offset 0 and `SNAP_4` with RGBA order. A `null` item is an unused descriptor, but it still counts **[Mesa]**.
- **Position is descriptor 0:** the position shader depends on this, and writes through the address in `r58`/`r59` with no descriptor **[asm]**. The varying shader uses `LEA_ATTR_IMM` with a descriptor number from 1 up **[asm]**.
- **Fragment descriptors start at 0**, without position, so both stages need their own array **[asm]**.
- Set `Varying count` in each RSD to the length of that stage's `varyings` **[Mesa]**.

### Textures and samplers

In Slang, the table is `[[vk::binding(0, 0)]] Texture2D images[]` and `[[vk::binding(1, 0)]] SamplerState samplers[]` **[ours]**. An array index is the hardware index. Set `Textures` and `Samplers` to contiguous 32-byte descriptors **[Mesa]**.

- A draw can pick any entry: `textured` takes an index from the root with no loop, and from a register for each quad, with a loop **[asm]**. The loop runs once per different texture and sampler pair in an 8-thread warp, so it's slower when neighbouring threads use different ones.
- The RSD's `Texture count` and `Sampler count` are 16 bits **[Mesa]**. Set them to the whole table's length, as PanVK does **[Mesa]**. It must be at least `count`, and longer than every dynamic index.
- What the GPU does with an index past the end, and its largest table size, are unknown. Check indices on the CPU.
- A fragment `messages` entry can also sample a texture (`var_tex`), and uses the same table.
- `Load` uses sampler 0, so it must be valid **[Mesa]**.

### RSD

From `pan_shader_prepare_rsd()` **[Mesa]**:

| Field | Value |
|---|---|
| `Shader` | Code address. PanVK aligns it to 128 bytes |
| `Attribute count`, `Uniform buffer count` | 0 |
| `Varying count` | The length of `varyings` |
| `Shader register allocation` | From `work_registers` |
| `Shader contains barrier` | `contains_barrier` |
| `Preload.Uniform count` | `push_uniforms` |
| Vertex `Preload` | `r58` position address lo, `r59` position address hi, `r61` vertex ID, `r62` instance ID |
| Fragment `Preload` | `r57` primitive ID (refused here), `r58` primitive flags, `r59` fragment position, `r61` sample mask/ID. Always set coverage (`r60`). `r0` to `r7` come from `messages`, not from `Preload` |

**Vertex only**, if `varying_shader` isn't `null`: `Secondary shader` is the code address + its `offset`. `Secondary preload` uses its `preload` and the same uniform count, and `Secondary shader register allocation` uses its `work_registers`.

**Fragment only:**

- `Shader modifies coverage` = `can_discard`, `Shader wait dependency 6` and `7` = `wait_6` and `wait_7`, and both `Message Preload`s come from `messages`.
- `Allow forward pixel to be killed` is true.
- `Allow forward pixel to kill` is `can_forward_kill`, but only for opaque draws that write the whole target. PanVK clears it when blending reads the target.
- With no depth or stencil, `Pixel kill operation` and `ZS update operation` are both `Weak Early`, or `Force Early` if `early_fragment_tests` is set (from `pan_earlyzs.c`). `Depth source` is `Fixed function`, and the depth and alpha test functions are `Always`.
- PanVK also sets `Sample mask` from the pipeline (all ones means no mask) and `Shader depth range fixed` to true.
- The fragment RSD is followed directly by one `Blend` descriptor per render target. Our shaders use the first, as `blend_descriptor_0` **[asm]**. Use fixed-function or opaque blending, with 4 components and `colour_type` as the register format. Blend shaders aren't supported: they'd need a return address, which the JSON doesn't have.

### Texture indices

On the keyboard, 960 neighbouring quads in one draw each picked one of three textures, with an index only known as the shader runs, and every pixel was right. They all used sampler 0, so picking different samplers hasn't been tested. Neither has leaving out the loop or the Mesa patch, so this doesn't show that the GPU needs them.

### Memory

Both are from the keyboard:

- **Coherency:** `murrine` allocates memory with `BASE_MEM_COHERENT_LOCAL`. Without it, the same draw had no faults and wrote the right positions, but the tiler dropped its triangle.
- **Tiler heap:** its end, `top`, must be a valid GPU address too. Our GPU has 35-bit addresses, and a heap ending at 2^35 faulted with `DATA_INVALID_FAULT`.

Code is in memory allocated with `BASE_MEM_PROT_GPU_EX`, which the GPU can't write. We haven't tried it without that flag.
