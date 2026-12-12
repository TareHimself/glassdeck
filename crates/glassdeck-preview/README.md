# glassdeck-preview

The app's canvas preview built as WebAssembly, drawing into a `<canvas>` through WebGL2. It takes the same events as `apps/desktop/src/canvasRenderer.ts`, so it can stand in for that file while the app's Rust side keeps running `keyboard.luau`. The app doesn't load it.

Build it, then generate its JavaScript bindings.

```sh
cargo build --release --target wasm32-unknown-unknown -p glassdeck-preview
wasm-bindgen --target web --out-dir <folder> target/wasm32-unknown-unknown/release/glassdeck_preview.wasm
```

On other targets the crate is empty, so `cargo test --workspace` builds it as nothing. It has no tests, and CI checks that it builds with `cargo check --target wasm32-unknown-unknown -p glassdeck-preview`.
