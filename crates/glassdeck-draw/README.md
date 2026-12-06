# glassdeck-draw

The values a canvas or shader key effect is drawn from each frame, whichever GPU driver draws it. These are the clock, the inputs its script wrote, and the panel and render sizes. glassdeck-gpu's Murrine backend reads them on the keyboard. The `gl` module draws with them through glow, for glassdeck-gpu, the desktop app's effect preview and glassdeck-preview.

The crate has no scripts and no OS calls, so it also builds for wasm32. The shaders it runs are GLSL ES 3.00, which desktop GL takes from 4.3, GLES from 3.0, and WebGL2.

## What would catch you out

- `render_size` rounds each side to an even number, at least 2, as every scaler handles even sizes.
- Murrine takes at most 16K words of inputs, and a canvas with inputs needs a `keyboard.luau` to write them. Call `input_word_count` before touching the GPU, as a failed draw counts as a driver failure.
- `GlCanvas` uploads every input on its first draw and only the changed ones after that, so pass every input's latest value along with the step's changes.
- `GlCanvas::draw` with no framebuffer draws to the default one, as WebGL's canvas has no framebuffer object.

## Testing

```sh
cargo test -p glassdeck-draw
```

The one test checks how Slang's uniform names, like `gd_inputs_0.bands_0.data_0[0]`, map back to input names. It needs no GPU.
