# glassdeck-preview

The app's canvas preview as WebAssembly: glassdeck-draw's `GlCanvas` drawing into a `<canvas>` through WebGL2, so the preview and the keyboard's GL path run the same drawing code. `apps/desktop/src/canvasRenderer.ts` wraps it.

`pnpm preview-wasm` in `apps/desktop` builds it and writes its JavaScript bindings to `src/generated/glassdeck-preview`. The app's `dev`, `dev:mock`, `build` and `test:e2e` scripts run it first. It needs the `wasm32-unknown-unknown` Rust target and `wasm-bindgen` at the same version as the crate's `wasm-bindgen` dependency.

On other targets the crate is empty, so `cargo test --workspace` builds it as nothing. The app's Playwright tests in `e2e/canvas.spec.ts` draw real canvas shaders with it.
