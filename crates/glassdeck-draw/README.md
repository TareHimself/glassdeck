# glassdeck-draw

The values a canvas or shader key effect is drawn from each frame, such as the clock and the inputs its script wrote, whichever GPU driver draws it. Its `gl` module draws with them through glow, for glassdeck-gpu, the desktop app's effect preview and glassdeck-preview.

The crate runs no scripts and makes no OS calls, so it also builds for wasm32. Its shaders are GLSL ES 3.00, which runs on desktop GL 4.3 and later, GLES 3.0 and later, and WebGL2.

## Testing

```sh
cargo test -p glassdeck-draw
```

The test needs no GPU.
