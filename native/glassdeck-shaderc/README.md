# glassdeck-shaderc

Our shader compiler for the keyboard's GPU, a Mali-G52 r1 (Bifrost v7). It's a small program built inside Mesa 26.3.1 that runs a shader through Mesa's Panfrost compiler the way PanVK does, and writes machine code for Murrine, our GPU driver.

glassdeck-slang runs the Windows build from `target/native` whenever it builds a `.board` with a canvas or shader key effect. Our own fixed shaders in `shaders/` go through a Docker build instead, and the results are committed in `compiled/`.

[ABI.md](ABI.md) describes the files it writes and the ABI the code follows. Change the tool, Murrine and ABI.md together.

## Build

The Windows program is built with the other native modules (see [native/README.md](../README.md#build)). silo builds it with llvm-mingw's Clang, whatever compiler your silo profile has, and it needs only DLLs that come with Windows 10 and 11.

It needs `-mno-ms-bitfields`, because Mesa relies on GCC's struct packing and Clang can't use that when it targets MSVC. Don't turn off the size checks that fail without it, because the GPU code could come out wrong.

To compile the fixed shaders, build the native modules first, then run `run.sh` from the repo root in Git Bash or WSL.

```sh
sh native/glassdeck-shaderc/run.sh          # shaders/*.slang -> compiled/
sh native/glassdeck-shaderc/run.sh --check  # fails if compiled/ is out of date
```

It builds the Docker image and compiles there with no network. Mesa and the base image are pinned by checksum, but the Debian packages aren't.

The Docker build uses GCC and the Windows build uses Clang. They don't make the same GPU code for every shader, though both pass the same tests on the keyboard. `compiled/` comes from the GCC build.

Both builds are optimised debug builds, so Mesa's assertions are on. A shader that gets past the tool's own checks but that Mesa can't compile stops the program on a Mesa assertion.

## Mesa patches

The builds apply the `.patch` files here to Mesa (`unused-unix-headers.patch` only on Windows), and each patch opens with a note on what it changes and why. None of them is meant to change what a shader calculates.

After changing Mesa's version or a patch, `run.sh --check` only shows that the output changed, not that it's right, so check `compiled/*.asm` by hand. In `textured.asm`, each `TEXC` must be inside its loop, before the jump out. Each shader should also have as many jumps to earlier clauses (loops) as before. The tool rejects code that jumps to its own clause, which would hang the GPU, but it can't catch every hang.

A change that alters the code the tool makes also means boards have to be built again. `cargo test -p glassdeck-slang -- --ignored` then fails and prints each new fingerprint to record.

## Writing shaders for it

Keep `half` values out of memory. Slang doesn't declare the 16-bit storage they need, so reading one through a pointer isn't rejected, but it has never been tested. Store floats and convert them.

## Canvases

```sh
sh native/glassdeck-shaderc/canvases.sh              # content/canvases/ -> target/canvas-murrine
sh native/glassdeck-shaderc/canvases.sh --test-data  # also packs boards and draws them with GL, for murrine-test
```

This compiles every canvas in `content/canvases/` with the Docker image `run.sh` builds, so run `run.sh` first. It keeps going after a failure, prints each function's code size, and exits with 1 at the end if any failed. `--test-data` is Windows only.

## Licence

`glassdeck_shaderc.c` follows the order of PanVK's lowering passes and copies parts of them, and the program links Mesa's libraries. Mesa's MIT notice is in `LICENSE.mesa`.
