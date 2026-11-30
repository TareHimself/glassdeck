# glassdeck-slang

Slang's compilation API, packing canvases, and making `.board`s. Host only: the CLI and desktop app compile canvases, so the keyboard never runs Slang.

It loads `glassdeck_slang` at run time with `libloading`. That library is the C++ wrapper in [`native/glassdeck-slang-native`](../../native). It gives Slang no files, only the sources it's passed. **So a canvas can't read files on this PC with `#include`, `import` or `__include`.** The ignored tests check this.

## Packing a canvas

A canvas folder holds `manifest.json`, `canvas.slang` and optionally `keyboard.luau`, `options.luau`, `host.luau` and `bridge.luau`. `pack::pack_canvas(compilers, luau, folder, out, preview)` checks it and packs its sources as they are into a background `.deck`. `compile::build_board(deck, out, compilers)` makes the keyboard's `.board` from any `.deck`:

```mermaid
flowchart LR
  f[folder] --> chk[type-check scripts, compile for ARM] --> deck[.deck]
  deck --> arm["ArmCompiler: GLSL 450 to GLSL ES 3.00"] --> board[.board]
  deck --> m["MurrineCompiler: SPIR-V, then glassdeck-shaderc"] --> board
```

1. Reflect the shader (with `slang/glassdeck.slang`, the glassdeck Slang API) into a `CanvasShape`: the `[Canvas]` function, its `[Inputs]` struct, scale and frame rate, its `[Target]` textures (one format, `[FormatRGBA8]` or `[FormatRGBA16F]`, and optionally `[Feedback]` and `[Scale]`) and its `[Pass(n)] [Writes("name")]` functions (`PassShape`), at most 4 of each.
2. Make the scripts' types in memory (`ScriptTypes`): the inputs, options and `bridge.luau`'s messages. **Nothing is written to the canvas's folder.**
3. Type-check each script with glassdeck-luau-check, using those types and the API's, which are built in.
4. Generate a glue module (entry point `gd_fragment`, inputs uniform `gd_inputs`), compile to GLSL, and rewrite it as GLSL ES 3.00 for the keyboard's GLES 3 driver. Each pass gets its own glue and shader. This has to work, even to pack the `.deck`.
5. Write the `.deck`, with `canvas.slang` and the scripts (see glassdeck-package).

## Making a board

`build_board` copies what the keyboard needs. For a canvas, it adds the code from both compilers. If it can't be compiled for Murrine, the board only has its GL shaders, `MurrineBuild::Failed` says why, and ARM's driver draws it. The app's Apply and the CLI's `background` and `theme` make boards for what they push. `glassdeck board` makes one for tests, or to build into a program.

Each compiler is a `CanvasCompiler`, with a `NAME` and a `CODE_VERSION`:

- **`ArmCompiler`** does step 4.
- **`MurrineCompiler`** makes each function's SPIR-V (`murrine`). Then `shaderc` runs `glassdeck-shaderc`, with a 10-second limit for each function, and checks that the driver can run the result.

`Compilers` keeps the last 256 pieces of code in `%APPDATA%\Glassdeck\cache\code`, named by compiler, code version, and the SHA-256 of the shader and whether there's a `keyboard.luau`. If all of those match, the code isn't compiled again. Each file starts with its own hash, so a damaged one is compiled again, and failures aren't kept. It's safe to delete the folder.

**Raise a compiler's `CODE_VERSION` whenever its code changes**, such as after changing Slang, `glassdeck.slang`, the glue, `essl`, or for Murrine, `glassdeck-shaderc` or its options. Otherwise canvases keep their old code. `testdata/code-versions.txt` has each version and a hash of what it makes from two test canvases. After such a change, run this, as the normal tests don't have the native libraries:

```sh
cargo test -p glassdeck-slang -- --ignored
```

It fails if the code changed but the version didn't, if a new version isn't recorded, or if the built-in gradient would come out differently. **A normal test fails after any change to `glassdeck.slang`, so this can't be forgotten**: do what the ignored tests say, then record its new hash. Another test asks for an API version when any part of the API changes: see [glassdeck-package](../glassdeck-package/README.md#api-versions). It can't notice a change that only affects other canvases. The keyboard never sees these versions: `MURRINE_VERSION` says whether it can load the code.

## Checking without packing

`pack::check_widget(luau, folder)` does steps 2 and 3 for a widget's `options.luau` and `host.luau`. The desktop app runs the same steps without packing, through `compile_canvas`, `canvas_problems` and `widget_problems`.

## Random values in canvases

`import glassdeck;` has `random3(int2 cell, uint seed = 0)`, which gives three values from 0 up to but not including 1, and `random`, which gives the first. Use `random3` when you need more than one, and a different `seed` for each use.

They use [PCG3D](https://github.com/markjarzynski/PCG3D) from [Jarzynski and Olano, JCGT 2020](https://www.jcgt.org/published/0009/03/02/). It's MIT, so its licence (`slang/LICENSE.pcg3d`) must go wherever `glassdeck.slang` does. A link to it isn't enough. `API_FILES` has both. It only uses whole numbers, so every GPU gives a cell the same values. GPUs can still disagree about which cell a pixel on an edge is in. Float hashes, such as `frac` of a big product, can differ between GPUs and compilers: one rounding step can turn almost 0 into almost 1.

On the keyboard's GPU, Mesa's code for PCG3D takes 11 instruction tuples for one value and 21 for three. The float hash the canvases used before took 9 and 29. These are counts, not timings.

## API

| Item | Role |
|---|---|
| `Slang::load(dir)` | Loads the wrapper from `dir` |
| `Slang::reflect(sources)` | `Declaration`s carrying user attributes |
| `Slang::compile(sources, entry, target, profile)` | Code for `Target::Spirv` or `Target::Glsl` |
| `Slang::has_profile(name)` | Whether Slang knows a profile |
| `Source { name, path, text }` | A module as text; later modules may import earlier ones |
| `ShaderError`, `Status` | Slang's diagnostics; `Status` mirrors `GdStatus` in `glassdeck_slang.h` |
| `canvas::CanvasShape`, `canvas::PassShape` | Canvas shape from reflection, glue and input definitions |
| `essl::fragment_to_essl` | GLSL 450 to GLSL ES 3.00, fragment shaders only |
| `pack::{pack_canvas, check_widget, is_canvas_folder}` | The pack steps |
| `pack::{compile_canvas, canvas_problems, widget_problems, CompiledCanvas, ScriptCheck}` | Compiling and checking without packing, for the desktop app |
| `compile::{Compilers, build_board, Built, MurrineBuild}` | Both compilers with their saved code, and making a board |
| `compile::{CanvasCompiler, ArmCompiler, MurrineCompiler}` | One compiler for each GPU driver |
| `shaderc::Shaderc` | Runs `glassdeck-shaderc` on one function |
| `pack::compile_murrine`, `murrine::Function` | Each function as SPIR-V for Murrine, with its own glue. `examples/canvas_spirv.rs` also uses it, for [`canvases.sh`](../../native/glassdeck-shaderc/README.md#canvases) |
| `pack::API_FILES` | `glassdeck.slang` and its licence. The desktop app gives each slangd a temporary copy |
| `types::ScriptTypes` | The types made from one package. `definitions(Script)` lists what a script is typed by, for both the checks and the desktop app's language servers. `untyped` is for a package that hasn't worked yet: its inputs and options can be anything |
| `types::{MessageTypes, message_problems, resource_problems}` | `bridge.luau`'s types, from unsaved text too, and the problems in it and in a widget's `assets/` |

## Platform

Needs `glassdeck_slang` and Slang's own libraries from `native/build.py`; see [native/README.md](../../native/README.md). The tests need no native library, except the ignored ones.
