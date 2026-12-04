# glassdeck-draw

What a canvas or key effect draws, whichever GPU draws it, and the GL backend that draws it through glow. glassdeck-gpu's Murrine backend, which draws the keyboard's display, reads the same values. This crate has no scripts and no OS calls, so it can also build for wasm32, for the app's previews in WebGL2.

## API

| Item | Role |
|---|---|
| `InputValue`, `Values` | What a script wrote to each input, ready to upload |
| `Clock`, `Step` | A frame's time, and the inputs that changed for it |
| `PANEL`, `render_size(scale)` | The panel's size, and a canvas's render size at its scale |
| `input_word_count`, `input_words`, `words_of` | Inputs as Murrine's 32-bit words |
| `gl::GlCanvas` | A canvas's passes and targets drawn with GL: each pass into its target, then the canvas. Only changed inputs are uploaded after the first frame |
| `gl::GlEffect`, `gl::PressValues` | A shader key effect drawn once per press |
| `gl::FullScreen` | The full-screen triangle linked with a fragment shader |

The shaders are GLSL ES 3.00, which desktop GL takes from 4.3, GLES from 3.0, and WebGL2.
