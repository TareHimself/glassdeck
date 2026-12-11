# glassdeck-gpu

The keyboard's GPU renderer, and the library under it. On the keyboard, glassdeck-receiver starts the `glassdeck-gpu` program for each canvas or image background, including the built-in gradient that shows when nothing else owns the screen, and once more for the key effect. Each runs as its own process and presents its buffers to the receiver over the compositor socket, so a canvas or key effect that fails stops only itself. The receiver also uses the library to draw widgets into the key layer.

On the PC, the desktop app's canvas and key effect previews and the receiver's Windows preview use the library, so a canvas's shaders and `keyboard.luau` run the same way there as on the keyboard. The GL drawing they share is in [glassdeck-draw](../glassdeck-draw/README.md).

## Running it

Each run does one job, named first: `canvas`, `image`, `effect` or `built-in-effect`. `canvas --board <board>` draws that canvas, and `canvas` alone draws the built-in gradient. The receiver adds `--compositor-fd`, and `--panel-rotation 180` for Flux's upside-down panel, and `--layout ansi|iso` places `script.keys`. The receiver builds these arguments from the same `Job` type glassdeck-gpu reads them into, in `src/job.rs`.

There are two more jobs for working on canvases:

```sh
glassdeck-gpu bench --frames 600 --board bg.board        # on the keyboard with no receiver, prints what the frames cost
glassdeck-gpu snapshot --out out.rgba --board bg.board   # one frame at 10 s, as raw RGBA
```

On Windows only `snapshot` works, and it takes an image background too. It runs the same shaders and script, and writes the first row of fragments first as the keyboard does, so the two pictures compare directly.

The keyboard build comes from `sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu`, and goes on the keyboard with the receiver. See [On the keyboard](../glassdeck-receiver/README.md#on-the-keyboard) in glassdeck-receiver's README.

## Drivers

On the keyboard, [Murrine](../murrine/README.md) draws everything glassdeck-gpu puts on the display. Backgrounds go on the display's video layer, which only takes compressed (AFBC) RGB buffers, and only Murrine draws into those. So only `bench` and `snapshot`, which draw off-screen, take `--driver`, and `--driver gl` picks ARM's driver. Murrine draws a canvas from the Murrine code in its `.board`, compiled on the host when the board was built. Nothing switches drivers. If Murrine fails, the canvas stops with an error as if its script had failed, and the receiver picks what to show next.

The program still opens GL and GBM when it draws with Murrine, because GBM allocates the display buffers. ARM's libgbm won't allocate the compressed layout, so a compressed buffer is a linear allocation with enough rows to hold one. `libgbm` and `libEGL` load at run time, so the cross-build needs neither.

A canvas frame isn't drawn when no input changed, no shader reads the clock and no target keeps a history (`[Feedback]`). glassdeck-gpu reads each shader's text to find uses of the clock, and counts a shader as reading it when it can't be sure. Key effects draw on their own layer at half the panel's size.

Murrine's GPU memory for widgets and canvases is never freed while the process runs, because the GPU could still be using it after an error.

## Testing

```sh
cargo test -p glassdeck-gpu
```

On Windows, the tests in `image::tests`, `widgets::tests`, `widgets::scenes` and `widgets::captures` draw with OpenGL 4.3, so they need a GPU. CI has none, and skips them with `-- --skip image::tests:: --skip widgets::tests:: --skip widgets::scenes:: --skip widgets::captures::`.

`the_built_in_gradient_matches_its_sources` fails when `content/canvases/gradient` has changed since `builtin/gradient.board` was built. Rebuild it on Windows, with the native modules built:

```sh
cargo run -p glassdeck -- board content/canvases/gradient --out crates/glassdeck-gpu/builtin/gradient.board
```

The test only compares sources. The board also holds Murrine code, and glassdeck-package refuses Murrine code from any other compiler version (`MURRINE_CODE`), so rebuild it after changing `native/glassdeck-shaderc` too.

## Widget test data

`testdata/widgets` and `testdata/captures` hold widget drawings that the tests here check on the PC, and that murrine-test checks on the keyboard. murrine-test reads them with its own code, so a change to their format needs a change there too.

`testdata/widgets` has scenes that between them use every kind of shape, each with what Murrine's widget shader gets as input and the GL painter's picture. On Windows, the tests check the files are current, draw each scene with the shader's maths in desktop GL to within 1 level per channel, and compare the pictures with the CPU rasteriser's. After changing a scene or the painter, write them again on Windows. This writes new pictures too, so it would accept a painter bug. Look at what changed before you commit.

```sh
cargo test -p glassdeck-gpu --lib write_the_scenes -- --ignored
```

`testdata/captures` has what the widgets in `content/widgets/` drew with made-up data, plus `groups` and `turned` with group layers and `wide` with a picture too big for the atlas. The tests draw each with the GL painter, and with `Planner` and the shader's maths. `stack` is several captures overlapping. Capturing again changes the times the clocks show, so look at the new pictures before you commit them. `write_the_stack` rebuilds `stack` from the captures as they are.

```sh
cargo test -p glassdeck-gpu --lib write_the_captures -- --ignored
cargo test -p glassdeck-gpu --lib write_the_stack -- --ignored
```

### File formats

A scene is `NAME.json` and `NAME.bin`. Numbers in the `.bin` are little-endian, and pictures are premultiplied RGBA8, first row first.

- The first `buffer_bytes` of the `.bin` are every pass's `GpuShape`s, laid out as in `native/glassdeck-shaderc/shaders/shared/widget_shape.slang`, then the `float4`s they read. Copy them to an address that's a multiple of 16, and add that address to each shape's `data` unless it's 0.
- `images` is the texture table that a shape's `image` indexes, and it's never empty. An image's pixels are at its `offset` in the `.bin`. When `offset` is null, it's a group layer the size of `area`, cleared to transparent.
- Draw `passes` in order, each into the layer at `target`, or into the final picture when `target` is null. `first_shape` and `shapes` pick its shapes, and `scissor` is x, y, width and height with y counted down from the first row. Blend with `source + destination * (1 - source alpha)`.
- The GL painter's picture of the result is at `reference_offset`, `area` in size.

A capture is `NAME.msgpack`, with the area, the origin, whether it's turned and the shapes as glassdeck-widget's `serde` feature writes them, and `NAME.rgba`, the GL painter's picture. `stack.msgpack` has a size, whether it's turned, and the captures from the bottom one up, each with where its top left goes.
