# glassdeck-slang

Compiles Slang shaders for the keyboard's GPU, packs canvases and shader key effects into `.deck`s, and builds `.board`s. The CLI and the desktop app use it on your PC. The keyboard never runs Slang.

It needs the native libraries and glassdeck-shaderc, which `native/build.py` builds (see [native/README.md](../../native/README.md)).

Canvases and effects import the `glassdeck` module from `slang/glassdeck.slang`. The [docs site](https://tarehimself.github.io/glassdeck/) covers the scripts that run beside a shader, and the samples in `content/canvases/` and `content/effects/` show the shaders themselves.

```sh
glassdeck pack content/canvases/aurora
glassdeck pack content/effects/ripple
```

Packing type-checks the scripts and compiles the shader for the app's previews. Whether it compiles for Murrine only matters once a `.board` is built from it. A canvas can't read files on your PC, so `#include` or `import` of a path fails.

Compiled code is cached in `%APPDATA%\Glassdeck\cache\code`, and deleting that folder is safe.

## Testing

```sh
cargo test -p glassdeck-slang
cargo test -p glassdeck-slang -- --ignored     # needs the native libraries in GLASSDECK_NATIVE or target/native
```

Run the ignored tests after changing Slang, `glassdeck.slang`, the glue, or glassdeck-shaderc and its options. When the code a compiler makes changes, they fail and print the new fingerprint to record, and the command to run if the built-in gradient would come out differently. A normal test fails after any edit to `glassdeck.slang` until you've run the ignored tests, so that step can't be skipped. Another fails with a new API fingerprint whenever the Slang module or the Luau API types change (see [glassdeck-package](../glassdeck-package/README.md#versions)).

## PCG3D

`glassdeck.slang` contains [PCG3D](https://github.com/markjarzynski/PCG3D), from [Jarzynski and Olano, JCGT 2020](https://www.jcgt.org/published/0009/03/02/), for its random values. It's MIT, so `slang/LICENSE.pcg3d` must go wherever `glassdeck.slang` does, and a link to it isn't enough.

PCG3D uses only whole numbers, so its values are the same on every GPU. Float hashes, such as `frac` of a big product, can differ between GPUs and compilers, so keep to whole-number hashes if you change it.
