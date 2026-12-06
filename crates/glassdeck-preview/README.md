# glassdeck-preview

The app's canvas preview built as WebAssembly, with glassdeck-draw's `GlCanvas` drawing into a `<canvas>` through WebGL2. It takes the same `program` and `frame` events as `apps/desktop/src/canvasRenderer.ts`, so it can stand in for that file while the app's Rust side keeps running `keyboard.luau`. The app doesn't load it.

```sh
cargo build --release --target wasm32-unknown-unknown -p glassdeck-preview
wasm-bindgen --target web --out-dir <folder> target/wasm32-unknown-unknown/release/glassdeck_preview.wasm
```

A page uses it from JavaScript like this.

```js
import init, { CanvasPreview } from "./glassdeck_preview.js";

await init();
const preview = new CanvasPreview(canvasElement);
preview.useProgram(JSON.stringify(programEvent));
preview.draw(time, delta, frameIndex, JSON.stringify(inputsWrittenSinceLastDraw));
preview.dispose();
```

`useProgram` refuses any size `render_size` can't produce, as it works out each scale from the width. JSON has no NaN, so a NaN float input arrives as null, and it stays NaN.

On other targets the crate is empty, so `cargo test --workspace` builds it as nothing. It has no tests, and CI checks that it builds with `cargo check --target wasm32-unknown-unknown -p glassdeck-preview`.
