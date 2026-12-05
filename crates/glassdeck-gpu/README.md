# glassdeck-gpu

The keyboard's GPU renderer. A binary that runs on the keyboard, plus a library shared with the receiver's Windows preview and the desktop app's canvas preview.

On the keyboard, glassdeck-receiver starts it whenever a canvas or an image owns the screen: the built-in gradient (shown when nothing else does), a canvas's or an image's `.board`. It draws into GBM scanout buffers and presents them over the compositor socket.

```mermaid
flowchart LR
  r[glassdeck-receiver] -- "--compositor-fd, Data, ScriptMessage" --> g[glassdeck-gpu]
  g -- "Register, Present, ScriptMessage" --> r
  g --> s[keyboard.luau] --> i["[Inputs] uniforms"] --> p["pass{n}.essl, into targets"] --> f[shader.essl]
```

## Library

The frame values (`InputValue`, `Clock`, `Step`, `Values`), `render_size` and the GL drawing (`GlCanvas`, `GlEffect`) are in [glassdeck-draw](../glassdeck-draw), shared with the Murrine backend here.

| Item | Role |
|---|---|
| `program::CanvasProgram` | A canvas's script and state (`CanvasState`) with glassdeck-draw's `GlCanvas`, which draws its GLSL ES shaders. `new(gl, files, print)`; its `state` has `deliver_options`, `deliver_message` and `take_messages` for `bridge`, and `inputs()`; `draw(gl, framebuffer, size, seconds)` returns the frame's cost, or `None` when nothing was drawn |
| `script::CanvasScript` | `keyboard.luau`: `load(source, messages, inputs, print)`, `deliver_options` (to `script.on_options`), `deliver_message`, `take_messages`, `frame`, `take_changes`, `unwritten` (inputs the script never set) |
| `image::Picture`, `image::ImageProgram` | An image background: decoded once, drawn once |
| `offscreen::Offscreen` | Windows only: a hidden WGL context (GL 4.3 core, which takes GLSL ES 3.00) and a framebuffer to read back, fragment row 0 first |
| `BUILT_IN`, `built_in()` | `content/canvases/gradient`, as the board `builtin/gradient.board` (id `core.glassdeck.gradient`), and the same opened as `CanvasFiles` |

Each pass draws into its target, then the canvas draws the screen, reading the targets as textures. A `[Feedback]` target swaps between two textures, so a pass reads its last frame. Only inputs written since the last draw are uploaded, and a frame where nothing changed and nothing reads the clock or keeps a history isn't drawn.

## Binary

```sh
glassdeck-gpu --compositor-fd <fd> [--canvas bg.board | --image bg.board]   # keyboard, as the receiver starts it
# On the keyboard, --driver murrine draws a canvas or image with Murrine
glassdeck-gpu --bench <frames> [--canvas bg.board]                        # keyboard, no receiver: frame costs
glassdeck-gpu --snapshot out.rgba [--canvas bg.board | --image bg.board]   # one frame at 10 s as raw RGBA
```

On Windows only `--snapshot` works, through the same shaders and script, so host and keyboard output compare directly.

## Drivers

- `CanvasState` has a canvas's script, clock and inputs, and works out which frames need drawing. It reads each GL shader's text for uses of the clock. If it isn't sure, it counts as using it, so a frame that changed is never skipped.
- `GlCanvas` draws with GL: ARM's driver on the keyboard, or WGL on the PC. `CanvasProgram` is a `CanvasState` and a `GlCanvas`.
- `MurrineCanvas` draws with Murrine, from the package's `murrine/` code. Each frame's passes are one submission, turned as they're drawn, and it waits for them to finish.
- `LiveCanvas`, which `glassdeck-gpu` uses on the keyboard, draws into `Buffers`: compressed ones for the display, which only Murrine draws into, or linear ones GL can read, for checks with either driver. If its driver fails, the canvas stops with an error.
- `live::image_for_display` draws an image background once with Murrine, compressed, and `live::draw_image` draws one with either driver into a linear buffer, for checks. Murrine turns it in the same pass, so it doesn't need a second one as GL does. It frees its GPU memory once the GPU has finished. After an error, the GPU may still be using that memory, so it's kept until the process exits.

`glassdeck-gpu` always opens GL and GBM, which allocates its display buffers. ARM's libgbm won't allocate a compressed layout, so `Gpu::compressed` allocates a linear buffer with enough rows for one.

`murrine-test` checks these off-screen on the keyboard:

- **Pictures:** `MurrineCanvas` draws all 12 canvases from their packages. Each comparison with the PC's and ARM's pictures is the same as before. Turned, each one's last frame is exactly the same picture. As before, chrome-silk and liquid-metal are over the limit.
- **Images:** `--images` draws two generated pictures, one with rows that need padding, both ways up. Ours, ARM's and the picture itself must all be within 1 level, and every pixel was exactly the same. It hasn't run on the live display yet.

On the keyboard, Murrine draws whatever goes on the display, compressed (AFBC 16x16, sparse, YTR) for the video layer, which takes no other RGB layout. `--driver gl` only works off-screen, with `--bench` or `--snapshot`. An image background has been drawn that way on the live display. In earlier one-time trials, it drew lava-lamp, aurora and tesseract with no errors. Tesseract only got 3.4 to 4 fps: see [glassdeck-shaderc's README](../../native/glassdeck-shaderc/README.md#canvases).

## Platform

- Linux: GBM and EGL, with no window. `libgbm` and `libEGL` load at run time, so the cross-build needs neither. Uses DRM and glassdeck-proto's compositor protocol.
- Windows: WGL through `offscreen`.
- Build for the keyboard with `sh device/keyboard-build.sh glassdeck-gpu`.

## Test

`the_built_in_gradient_matches_its_sources` fails when `content/canvases/gradient` or `glassdeck.slang` changed without repacking. Repack with:

```sh
glassdeck board content/canvases/gradient --out crates/glassdeck-gpu/builtin/gradient.board
```

The test doesn't notice a new `glassdeck-shaderc` or `MURRINE_CODE`, so repack after changing either.

### Widget scenes

`testdata/widgets` holds scenes for checking Murrine: what its shader (`native/glassdeck-shaderc/shaders/widgets.slang`) is given, and the picture the GL painter draws. Between them they cover every kind of shape. On Windows, the tests:

- check the files are up to date, except each reference's pixels, which can differ a little between GPUs
- draw each scene from its files with the Slang shader's maths in desktop GL, and allow 1 level of difference in each channel
- compare the references with the CPU rasteriser's pictures, except for `images` and `turned`, which it can't draw

After changing a scene or the painter, write them again on Windows:

```sh
cargo test -p glassdeck-gpu --lib write_the_scenes -- --ignored
```

Then look at what changed. This also writes new references, so it would accept a painter bug too.

Each scene is `NAME.json` and `NAME.bin`. Everything in `NAME.bin` is little-endian, and offsets are in bytes from its start:

| In `NAME.bin` | |
|---|---|
| From 0 to `buffer_bytes` | Every pass's `GpuShape`s, then the `float4`s they read. Copy it to an address that's a multiple of 16, and add that address to each shape's `data` unless it's 0 |
| Each image's `offset` | Its pixels, as premultiplied RGBA8 with no padding, first row first |
| `reference_offset` | The final picture, `area` in size, in the same format |

`NAME.json` also has:

| Key | Meaning |
|---|---|
| `area` | `WidgetRoot.area`, and the size of the final picture and of every layer |
| `images` | The texture table, so a shape's `image` is an index into it. There's always at least one. If its `offset` is `null`, it's a group layer, so clear it to transparent |
| `passes` | Draw them in order, and finish each one before a later one samples its layer. `target` is the index of the layer it draws into, or `null` for the final picture, which also starts out transparent |
| A pass's `first_shape`, `shapes` | Which shapes it draws. `WidgetRoot.shapes` points at the first |
| A pass's `turned` | `WidgetRoot.turned` |
| A pass's `scissor` | x, y, width and height to draw in, with y down from the first row |

Passes blend premultiplied colours: `source + destination * (1 - source alpha)`. Layers and the final picture are RGBA8.

### Captured widgets

`testdata/captures` holds shapes to draw with both painters, and the GL painter's picture of them. Six are what the widgets in `content/widgets/` drew with made-up data. `groups` and `turned` have group layers, and `wide` has a picture too big for the atlas. On Windows, the tests draw them with the GL painter, and with `Planner` and the Slang shader's maths in desktop GL. `murrine-test` draws them on the keyboard with `MurrinePainter`.

To capture them again on Windows:

```sh
cargo test -p glassdeck-gpu --lib write_the_captures -- --ignored
```

Every capture changes the times the clocks show. This also writes new pictures, so look at them first.

`NAME.msgpack` is the area, the origin, whether it's turned, and the shapes, as `glassdeck-widget`'s `serde` feature writes them. `NAME.rgba` is the picture, as premultiplied RGBA8, first row first.

`stack.msgpack` is a size, whether it's turned, and captures from the bottom one to the top, each with where its top left goes. They overlap, and `stack.rgba` is the GL painter's picture of them. To write it again from the kept captures, such as after capturing them again:

```sh
cargo test -p glassdeck-gpu --lib write_the_stack -- --ignored
```

### Redrawing what changes

`Screen` keeps each widget on its own layer, and they can overlap. It also keeps which parts of each display buffer are out of date. Both painters redraw just those, and `ShapePainter::redraw` does it with GL. For Murrine, `Planner` plans a pass for each of those parts. The pass clears it, then draws every widget that touches it, from the bottom layer to the top. The GPU doesn't write anything outside a pass's area, so the old pixels there never have to be loaded.

- On the PC, the tests make random changes with overlapping widgets, and check that each buffer matches a full redraw after every update, even when it missed some.
- On the keyboard, `murrine-test` does the same with changes to the captures, and the pixels have to match exactly.

### Drawing for the display

`MurrineDisplay` draws into the receiver's two key layer buffers with Murrine. It imports them as dma-bufs, and draws the viewport it is given (the receiver gives the whole panel: widgets with the key labels over them) in each, in the display's byte order. `redraw` checks that every job of the last one worked before it starts. `finish` checks that without drawing, so the receiver uses it as soon as a redraw is on screen. Both only give the display back if nothing failed. Its memory is never freed, since the GPU could still be using it.

On the keyboard, `murrine-test` draws with it into two 1920x1080 dma-bufs of its own. It makes 60 partial redraws, then undoes the changes, and compares both with the GL painter's picture. It never uses the display's buffers, and says it was skipped if it can't allocate any. Failing after it has started hasn't been tested, as that takes a GPU fault.
