# glassdeck-gpu

The keyboard's GPU renderer, and the library under it. On the keyboard, glassdeck-receiver starts a `glassdeck-gpu` process for each canvas or image background, including the built-in gradient, and another for the key effect, so a canvas or key effect that fails stops only itself. The receiver also uses the library to draw widgets.

On the PC, the desktop app's previews and the receiver's Windows preview use the library, so a canvas runs the same way there as on the keyboard.

## Working on canvases

```sh
glassdeck-gpu bench --frames 600 --board bg.board        # on the keyboard with no receiver, prints what the frames cost
glassdeck-gpu snapshot --out out.rgba --board bg.board   # one frame at 10 s, as raw RGBA
```

On Windows only `snapshot` works. It draws the same picture as the keyboard, so you can compare the two directly. Add `--driver gl` to either to draw with ARM's driver instead of Murrine.

Apart from those two, everything on the keyboard is drawn by [Murrine](../murrine/README.md), with no fallback to ARM's driver. If Murrine fails, the canvas stops with an error as if its script had failed.

Build it for the keyboard with `sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu`. It goes on the keyboard with the receiver, as [On the keyboard](../glassdeck-receiver/README.md#on-the-keyboard) describes.

## Testing

```sh
cargo test -p glassdeck-gpu
```

On Windows, the image and widget tests draw with OpenGL, so they need a GPU. CI has none and skips them.

`the_built_in_gradient_matches_its_sources` fails when `content/canvases/gradient` has changed since `builtin/gradient.board` was built. Rebuild the board on Windows with the native modules built. Rebuild it after changing `native/glassdeck-shaderc` too, because the board holds code from that compiler.

```sh
cargo run -p glassdeck -- board content/canvases/gradient --out crates/glassdeck-gpu/builtin/gradient.board
```

`testdata/widgets` and `testdata/captures` hold widget drawings that the tests here check on the PC, and that murrine-test checks on the keyboard with its own reader, so a change to their format needs a change there too. After changing a scene, the painter or a sample widget, write them again on Windows.

```sh
cargo test -p glassdeck-gpu --lib write_the_scenes -- --ignored
cargo test -p glassdeck-gpu --lib write_the_captures -- --ignored
cargo test -p glassdeck-gpu --lib write_the_stack -- --ignored
```

These write new pictures too, so a painter bug would end up in them without failing a test. Look at what changed before you commit.
