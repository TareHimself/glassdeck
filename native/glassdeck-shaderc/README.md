# glassdeck-shaderc

Our shader compiler for the keyboard's GPU, a Mali-G52 r1 (Bifrost v7). It's a small program built inside Mesa 26.3.1. It takes a SPIR-V vertex and fragment shader pair, runs them through Mesa's Panfrost compiler with the lowering passes in the order PanVK runs them, and writes machine code that Murrine, our GPU driver, runs. It refuses shader features Murrine doesn't support.

`crates/glassdeck-slang` runs the Windows build from `target/native` whenever it packs a canvas or key effect for the keyboard. Our own fixed shaders in `shaders/` (`triangle`, `textured`, `image` and `widgets`) are compiled by a Docker build instead, and the results are committed in `compiled/`, where murrine, murrine-test and glassdeck-gpu include them.

```sh
glassdeck-shaderc --vertex FILE.spv:ENTRY --fragment FILE.spv:ENTRY --out PREFIX [--pilot] [--aligned-pointers]
```

The two stages compile together, because their varyings and push uniforms have to match. It writes `PREFIX.vert.bin` and `PREFIX.frag.bin` with the code, `PREFIX.json` with what Murrine needs to set up the draw, and `PREFIX.asm`, Mesa's disassembly, for reading. glassdeck-slang always passes `--pilot` and `--aligned-pointers`. With `--pilot`, work that's the same for every pixel can move into a compute shader, `PREFIX.pilot.bin`, which Murrine runs once before the draw. `--aligned-pointers` promises that every pointer in the root is aligned to 64 bytes, so loads can be wider. murrine's `Frame` places everything at that alignment, so don't lower it.

## Build

The Windows program is built with the other native modules (see [Build](../README.md#build)). silo builds it with llvm-mingw's Clang, whatever compiler your silo profile has, and it needs only DLLs that Windows 10 and 11 include.

It needs `-mno-ms-bitfields`, because Mesa relies on GCC's struct packing and Clang can't use that when it targets MSVC. Don't turn off the size checks that fail without it, as the GPU code could come out wrong.

For the fixed shaders, run this from the repo root in Git Bash or WSL, after building the native modules:

```sh
sh native/glassdeck-shaderc/run.sh          # shaders/*.slang -> compiled/
sh native/glassdeck-shaderc/run.sh --check  # fails if compiled/ is out of date
```

It compiles Slang to SPIR-V on your PC with `slangc` from `target/native` (or `GLASSDECK_NATIVE`), then builds the `glassdeck-shaderc` Docker image and compiles the SPIR-V there with no network. Mesa and the base image are pinned by checksum, but the Debian packages aren't. It also writes `compiled/desktop/`, the widget shader's maths as desktop GLSL for glassdeck-gpu's tests, and `compiled/layout.txt`, the compiled offsets of the structs in `shaders/shared/widget_shape.slang`. glassdeck-gpu's tests check `gpu_shape.rs` against that file.

The Docker build uses GCC and the Windows build uses Clang. They don't make the same GPU code for every shader, though both pass the same tests on the keyboard. `compiled/` comes from the GCC build.

Both builds are optimised debug builds, so Mesa's assertions and NIR validation are on. Anything that gets past the tool's own checks but that Mesa can't compile stops the program on a Mesa assertion.

## Mesa patches

Both builds apply these patches to Mesa.

- `pin-bifrost-textures.patch` keeps a texture read with a per-thread index inside the loop Mesa builds for `NonUniformResourceIndex()`. Without it, Mesa moves the read back out of the loop, where threads have different indices again.
- `fuse-bifrost-shifts.patch` folds a constant shift into the bitwise instruction that uses it, which Bifrost allows, so `v ^= v >> 16` takes one instruction instead of two.
- `schedule-bifrost-long-chains.patch` schedules the longest chains of dependent instructions first, so they get something to pair with. It also stops the compiler if a branch isn't last in its block, as that could hang the GPU.
- `pair-bifrost-instructions.patch` lets a multiply-add and an add share a tuple when Mesa counted one register read too many, such as a value the add takes straight from the multiply-add.
- `iadd-on-bifrost-fma.patch` lets a signed 32-bit add use the FMA slot. Mesa only allowed unsigned adds there, though without saturation both add the same bits.

The Windows build also applies `unused-unix-headers.patch`, which removes two unused includes that Windows doesn't have. Both builds edit Mesa's `meson.build` so it builds all of NIR without a driver, and add the tool as `src/panfrost/glassdeck`.

None of the patches is meant to change what a shader calculates. After changing Mesa's version or a patch, `run.sh --check` only shows that the output changed, not that it's right. Check `compiled/*.asm` by hand. In `textured.asm`, each `TEXC` must be inside its loop, before the jump out. Each shader should also have as many jumps to earlier clauses (loops) as before. The tool refuses code that jumps to its own clause, which would hang the GPU, but it can't catch every hang.

If a change to the tool, its options or a patch changes the code it makes, the Murrine compilers' code fingerprints change too, and boards packed before are packed again. `cargo test -p glassdeck-slang -- --ignored` then fails and prints each new fingerprint to record.

## What it accepts

Shaders get one push constant block, the root, and can follow pointers in it to anything else in memory. Textures and samplers come from one shared table (`[[vk::binding(0, 0)]] Texture2D images[]` and `[[vk::binding(1, 0)]] SamplerState samplers[]`), and only 2D textures with `Sample`, `SampleBias`, `SampleLevel` and `Load` work. An index that can differ between threads has to be marked `NonUniformResourceIndex()`. The root, the 24-byte viewport and any pilot results share 512 bytes of push uniforms.

It refuses vertex inputs, uniform and storage buffers, storage images, memory writes, and any SPIR-V capability or warning it doesn't expect.

Keep `half` values out of memory. Slang doesn't declare the 16-bit storage they need, so reading one through a pointer isn't refused, but it has never been tested. Store floats and convert them.

## Where the output format is defined

[ABI.md](ABI.md) describes the files it writes, the JSON, and the ABI the code follows. `write_info` in `glassdeck_shaderc.c` writes the JSON, and `crates/murrine/src/program.rs` reads it, refusing unknown keys. `pipeline.rs` and `draw.rs` beside it fill in the GPU's descriptors from those fields, as Mesa's `pan_shader_prepare_rsd` and PanVK do. Change the tool, Murrine and ABI.md together.

`shaders/shared/widget_shape.slang` defines what glassdeck-gpu's widget painter passes to `widgets.slang`, and `crates/glassdeck-gpu/src/gpu_shape.rs` has the same structs. `widgets.slang` loads with `loadAligned<16>`, so every address the painter passes has to be a multiple of 16.

## Canvases

```sh
sh native/glassdeck-shaderc/canvases.sh              # content/canvases/ -> target/canvas-murrine
sh native/glassdeck-shaderc/canvases.sh --test-data  # also packs boards and draws them with GL, for murrine-test
```

This compiles every canvas in `content/canvases/` with the Docker image `run.sh` builds, so run `run.sh` first. It keeps going after a failure, prints each function's code size and stack, and exits with 1 at the end if any failed. `--test-data` is Windows only and uses the Windows `glassdeck-shaderc`.

## Licence

`glassdeck_shaderc.c` follows the order of PanVK's lowering passes and copies parts of them, and the program links Mesa's libraries. Mesa's MIT notice is in `LICENSE.mesa`.
