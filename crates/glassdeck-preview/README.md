# glassdeck-preview

A WebAssembly build of the app's canvas preview, drawing into a `<canvas>` through WebGL2. It could replace `apps/desktop/src/canvasRenderer.ts`, but the app doesn't use it.

Build it, then generate its JavaScript bindings.

```sh
cargo build --release --target wasm32-unknown-unknown -p glassdeck-preview
wasm-bindgen --target web --out-dir <folder> target/wasm32-unknown-unknown/release/glassdeck_preview.wasm
```

On other targets the crate is empty, so `cargo test --workspace` builds it as nothing. It has no tests, and CI checks that it builds with `cargo check --target wasm32-unknown-unknown -p glassdeck-preview`.
