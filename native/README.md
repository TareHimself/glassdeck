# native

The native libraries and programs Glassdeck uses on your PC, and the [silo](https://github.com/TareHimself/silo) recipes that build them. None of them run on the keyboard.

Three are small C libraries that wrap Slang's compiler, Luau's type checker and ARM's astcenc, and the crates load them at run time. The build also collects `luau-lsp` and `slangd` for the desktop app's editors, Slang's `slangc`, and [`glassdeck-shaderc`](glassdeck-shaderc/README.md), our compiler for the keyboard's GPU.

## Build

You need `uv`, Python 3.13 or later, and Visual Studio's C++ tools. uv fetches silo from git, at the commit `pyproject.toml` pins. The first time, let silo find your compiler, then build.

```sh
cd native
uv run silo profile detect --compiler msvc
uv run python build.py
```

Everything goes into `target/native`, with the licence files of every package it used in `target/native/licenses/` for the [notices](../notices/README.md).

The build stops at the first module that fails. `glassdeck-shaderc` only builds on Windows, so on other systems that's where it stops.

Recipes for the dependencies are in `recipes/`. Slang, luau-lsp and llvm-mingw come from upstream's release archives, checked by SHA-256, and Luau and astcenc are built from source at pinned commits. Luau is the same release that `mlua` runs, so scripts are type-checked by the same Luau that runs them, and an update has to change both.

## Where programs find them

Dev builds of the `glassdeck` CLI and the desktop app use `GLASSDECK_NATIVE` when it's set. Release builds ignore it. Otherwise they use `../native` from their own folder if that exists, which is how a dev build in `target/debug` finds `target/native`, or else their own folder.

## Changing a wrapper

Each wrapper is a CMake project, and the header in its `src/` documents its C API. The crate that loads a wrapper has a copy of the header's status codes, so change both together.

## Test

Nothing in this folder has tests of its own. Tests elsewhere that need these libraries are ignored by default, and look in `GLASSDECK_NATIVE` or `target/native`. Run them with `--ignored`.

```sh
cargo test -p glassdeck-slang -- --ignored
cargo test -p glassdeck-astc -- --ignored
```
