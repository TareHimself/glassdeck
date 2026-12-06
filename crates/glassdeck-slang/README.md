# glassdeck-slang

Compiles Slang shaders for the keyboard's GPU, packs canvases and shader key effects into `.deck`s, and builds `.board`s. Host only. The CLI and the desktop app use it, and the keyboard never runs Slang.

It loads `glassdeck_slang`, the C++ wrapper over Slang's compilation API in [native/glassdeck-slang-native](../../native), at run time with `libloading`. Murrine code comes from `glassdeck-shaderc`, which it runs as a separate program, and board pictures are encoded through `glassdeck_astc`. All three come from `native/build.py` (see [native/README.md](../../native/README.md)).

Canvases and effects import the `glassdeck` module from `slang/glassdeck.slang`. The [docs site](https://tarehimself.github.io/glassdeck/) covers the scripts that run beside a shader, and the samples in `content/canvases/` and `content/effects/` show the shaders themselves.

## Packing

```sh
glassdeck pack content/canvases/aurora
glassdeck pack content/effects/ripple
```

A canvas folder has `canvas.slang` and a shader effect folder has `effect.slang`, each with optional `keyboard.luau`, `options.luau`, `host.luau` and `bridge.luau`. `pack_canvas` and `pack_shader_effect` run these steps, then call glassdeck-package's `pack_folder`.

1. Reflect the shader with the `glassdeck` module to read its shape, which is the canvas or effect function, its inputs, and a canvas's passes and targets.
2. Build each script's types in memory from that shape, the options and `bridge.luau`. Nothing is written to the folder.
3. Type-check each script with glassdeck-luau-check.
4. Compile the shader to GLSL ES 3.00, which ARM's driver and the app's previews run. This has to work even to pack the `.deck`. Whether it compiles for Murrine only matters for a `.board`.

A package made for an older API is packed even when its scripts don't type-check, with a warning, as the types are this API's and the script may still work on it.

Widgets and script key effects have no shader. `check_package_scripts` type-checks their `options.luau` and `host.luau`, and checks `bridge.luau` and their `assets/`. The desktop app runs the same checks without packing, through `compile_canvas`, `compile_shader_effect`, `canvas_problems`, `widget_problems` and `effect_problems`.

## Building boards

`compile::build_board` makes the keyboard's `.board` from any `.deck`. For a canvas or shader effect it compiles the shader for ARM's driver and for Murrine, and fails if either can't compile it. The app's Apply and the CLI's `background`, `effect` and `theme` build boards for what they push, and `glassdeck board <folder or .deck> --out <file>` builds one for tests or to build into a program.

`glassdeck-shaderc` runs once per shader function, with a 10-second limit each, as Mesa's code exits the whole process on anything it can't compile.

`Compilers` keeps the last 256 compiled results in `%APPDATA%\Glassdeck\cache\code`, named by compiler, its code fingerprint, and the SHA-256 of the shader and whether it has a `keyboard.luau`. When all of those match, the shader isn't compiled again. Each file starts with its own hash, so a damaged one is compiled again, and failures aren't kept. Deleting the folder is safe.

A canvas can't read files on your PC. Slang gets only the sources passed to it, so `#include`, `import` or `__include` of a path fails.

## Testing

```sh
cargo test -p glassdeck-slang
cargo test -p glassdeck-slang -- --ignored     # needs the native libraries in GLASSDECK_NATIVE or target/native
```

The normal tests don't load the native libraries, and the ignored ones do.

Each compiler has a `CODE` fingerprint, a hash of what it makes from the sample canvases and effects in `src/compile.rs`'s tests, and the cache is keyed on it. After a change to Slang, `glassdeck.slang`, the glue, `essl`, or for Murrine, `glassdeck-shaderc` or its options, run the ignored tests. They fail with the fingerprint to record when a compiler's code changed, and with the command to run when the built-in gradient (`crates/glassdeck-gpu/builtin/gradient.board`) would come out differently. The Murrine fingerprints are kept in glassdeck-package as `MURRINE_CANVAS_CODE` and `MURRINE_EFFECT_CODE`, as the keyboard checks a board's Murrine code against them.

A normal test fails after any edit to `glassdeck.slang` until you've run the ignored tests and updated `SLANG_MODULE`, so that step can't be forgotten. Another fails with a new `API_FINGERPRINT` to record whenever the Slang module or the Luau API types change (see [glassdeck-package](../glassdeck-package/README.md#versions)).

`examples/canvas_spirv.rs` writes each function of a canvas as SPIR-V, for `canvases.sh` in [glassdeck-shaderc](../../native/glassdeck-shaderc/README.md).

## PCG3D

`glassdeck.slang` contains [PCG3D](https://github.com/markjarzynski/PCG3D), from [Jarzynski and Olano, JCGT 2020](https://www.jcgt.org/published/0009/03/02/), for its random values. It's MIT, so `slang/LICENSE.pcg3d` must go wherever `glassdeck.slang` does, and a link to it isn't enough. `pack::API_FILES` holds both, and the desktop app writes both to a temporary folder for each slangd it starts.

PCG3D uses only whole numbers, so a cell's values are the same on every GPU. Float hashes, such as `frac` of a big product, can differ between GPUs and compilers.
