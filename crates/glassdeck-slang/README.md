# glassdeck-slang

Slang's compilation API, and `glassdeck pack` for canvases. Host only: canvases are compiled when packing (by the CLI or the desktop app), so the keyboard never runs Slang.

It loads `glassdeck_slang` at run time with `libloading`. That library is the C++ wrapper in [`native/glassdeck-slang-native`](../../native).

## Packing a canvas

A canvas folder holds `deck.json`, `canvas.slang` and optionally `keyboard.luau`, `options.luau`, `host.luau` and `bridge.luau`. `pack::pack_canvas(slang, luau, folder, out)` turns it into a background `.deck`:

```mermaid
flowchart LR
  s[canvas.slang] --> r[reflect] --> shape[CanvasShape]
  shape --> glue[glue module per pass and canvas] --> c[compile to GLSL 450] --> e[essl::fragment_to_essl] --> deck[.deck]
  shape --> t[".glassdeck/ types"] --> chk[type-check scripts] --> deck
```

1. Reflect the shader (with `slang/glassdeck.slang`, the glassdeck Slang API) into a `CanvasShape`: the `[Canvas]` function, its `[Inputs]` struct, scale and frame rate, its `[Target]` textures (one format, `[FormatRGBA8]` or `[FormatRGBA16F]`, and optionally `[Feedback]` and `[Scale]`) and its `[Pass(n)] [Writes("name")]` functions (`PassShape`), at most 4 of each.
2. Write `.glassdeck/` beside the sources: the API definitions plus generated `inputs.d.luau`, `options.d.luau` and the bridge types (`keyboard-bridge.d.luau`, `host-bridge.d.luau`), for editors and the checks.
3. Type-check each script with glassdeck-luau-check.
4. Generate a glue module (entry point `gd_fragment`, inputs uniform `gd_inputs`), compile to GLSL, and rewrite it as GLSL ES 3.00 for the keyboard's GLES 3 driver. Each pass gets its own glue and shader.
5. Write the manifest with the canvas's `details`, `shader.essl`, `pass{n}.essl` and the scripts (see glassdeck-package).

6. For a `Destination::Keyboard`, also compile each function for our own Mali driver: `mali` makes its SPIR-V, then `shaderc` runs `glassdeck-shaderc`, with a 10-second limit for each function, and checks that the driver can run the result. The code goes in `mali/` in the package. If any of it can't be made, the canvas still packs with its GL shaders, and `GpuCode::Failed` says why.

The app's Apply packs for the keyboard. Exports, and `glassdeck pack` without `--for-keyboard`, are for sharing, so they leave the code out: it only works on this GPU, and goes out of date. With `--for-keyboard`, `glassdeck pack` still writes the `.deck` if the code can't be made, but exits with an error. The keyboard only uses the code with `glassdeck-gpu --canvas-driver mali`. By default it draws canvases with GL, and the receiver can't choose ours yet.

`pack::check_widget(luau, folder)` does steps 2 and 3 for a widget's `options.luau` and `host.luau`. The desktop app runs the same steps without packing, through `compile_canvas`, `canvas_problems` and `widget_problems`.

## Random values in canvases

`import glassdeck;` has `random3(int2 cell, uint seed = 0)`, which gives three values from 0 up to but not including 1, and `random`, which gives the first. Use `random3` when you need more than one, and a different `seed` for each use.

They use [PCG3D](https://github.com/markjarzynski/PCG3D) from [Jarzynski and Olano, JCGT 2020](https://www.jcgt.org/published/0009/03/02/). It's MIT, so its licence (`slang/LICENSE.pcg3d`) must go wherever `glassdeck.slang` does. A link to it isn't enough. `write_slang_api` writes both. It only uses whole numbers, so every GPU gives a cell the same values. GPUs can still disagree about which cell a pixel on an edge is in. Float hashes, such as `frac` of a big product, can differ between GPUs and compilers: one rounding step can turn almost 0 into almost 1.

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
| `pack::{Destination, GpuCode, PackedCanvas}` | Who a canvas is packed for, and what came of its code for our own driver |
| `shaderc::Shaderc` | Runs `glassdeck-shaderc` on one function |
| `pack::compile_mali`, `mali::Function` | Each function as SPIR-V for our own Mali driver, with its own glue. `examples/canvas_spirv.rs` also uses it, for [`canvases.sh`](../../native/glassdeck-shaderc/README.md#canvases) |
| `pack::write_slang_api` | Brings a folder's `glassdeck.slang` up to date, for slangd. The desktop app keeps one for every package, in `%LOCALAPPDATA%\Glassdeck\slang` |
| `pack::write_message_types` | Writes each half's bridge types into `.glassdeck/` (`TYPES_FOLDER`) from unsaved `bridge.luau` text, for the language servers |

## Platform

Needs `glassdeck_slang` and Slang's own libraries from `native/build.py`; see [native/README.md](../../native/README.md). The tests cover `canvas` and `essl` and need no native library.
