# glassdeck-preview

The app's canvas preview as WebAssembly: glassdeck-draw's `GlCanvas` drawing into a `<canvas>` with WebGL2. It takes the canvas preview's `program` and `frame` events as they are, so it can stand in for `apps/desktop/src/canvasRenderer.ts`. The app's Rust side keeps running `keyboard.luau`. **Not used by the app yet.**

## Build

```sh
cargo build --release --target wasm32-unknown-unknown -p glassdeck-preview
wasm-bindgen --target web --out-dir <folder> target/wasm32-unknown-unknown/release/glassdeck_preview.wasm
```

On other targets the crate is empty, so `cargo test --workspace` builds it as nothing.

## API

| Item | Role |
|---|---|
| `new CanvasPreview(canvas)` | A WebGL2 context on the canvas, as `canvasRenderer.ts` makes one |
| `useProgram(json)` | A new run: the `program` event as JSON. Each size must be one `render_size` gives, or it's refused |
| `draw(time, delta, index, inputsJson)` | One frame: the clock, and the inputs written since the last draw. A float that arrives as null (NaN) stays NaN |
| `dispose()` | Frees its GL objects |

## The trial (3 Dec)

Against `canvasRenderer.ts`, in Edge, on the flow and aurora samples (960x540, one pass, rgba16f targets, one with feedback), 600 frames each:

| | `canvasRenderer.ts` | glassdeck-preview |
|---|---|---|
| Pixels after 120 frames | | identical, every byte |
| Per frame, waiting for the GPU | 0.14 to 0.17 ms | 0.16 to 0.18 ms |
| Per frame, pipelined | 0.010 to 0.016 ms | 0.015 to 0.017 ms |
| Size | about 8 KB of source | 523 KB WASM (128 KB gzipped) and 35 KB JS (6.5 KB gzipped), built with `opt-level = "z"`, LTO, one codegen unit and `panic = "abort"` |
| Start | | about 20 ms for the JS, 160 ms to fetch and compile the WASM |
