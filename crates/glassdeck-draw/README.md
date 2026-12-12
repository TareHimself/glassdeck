# glassdeck-draw

Draws canvases and shader key effects with OpenGL, for glassdeck-gpu and the desktop app's previews. It also holds what they're drawn from each frame, like the time and the values their script set, so Murrine draws from the same values.

The crate runs no scripts and makes no OS calls, so it also builds for wasm32. Its shaders are GLSL ES 3.00, which runs on desktop GL 4.3 and later, GLES 3.0 and later, and WebGL2.

## Testing

```sh
cargo test -p glassdeck-draw
```

The test needs no GPU.
