# native

The C and C++ code Glassdeck's host programs load at run time, and the [silo](https://github.com/TareHimself/silo) recipes that build it. Nothing here runs on the keyboard.

Slang's compiler and Luau's type checker are wrapped in two small C libraries, `glassdeck_slang` and `glassdeck_luau_check`, which `crates/glassdeck-slang` and `crates/glassdeck-luau-check` load with `libloading`. A third, `glassdeck_astc`, wraps ARM's astcenc for `crates/glassdeck-astc`. It's built twice, for SSE4.1 and AVX2, and glassdeck-astc loads the fastest one your CPU runs. The build also collects `luau-lsp` and `slangd` for the desktop app's editors, Slang's `slangc`, and [`glassdeck-shaderc`](glassdeck-shaderc/README.md), our compiler for the keyboard's GPU.

## Build

You need `uv` and Python 3.13 or later. silo itself comes from git, pinned in `pyproject.toml`.

```sh
cd native
uv run python build.py
```

`build.py` runs `silo build` on every folder with a `silopkg.py`, writes a report for each to `build-report/<module>/`, copies each module's `bin/` into `target/native`, and copies the licence files of every package it used into `target/native/licenses/<package>/` for the [notices](../notices/README.md). It stops at the first module that fails. `glassdeck-shaderc` is Windows only, so on other systems the build stops there.

Recipes for the dependencies are in `recipes/`, through the `glassdeck` registry in `silo.config.toml`. Slang, luau-lsp and llvm-mingw are upstream's release archives, checked by SHA-256. The Slang and luau-lsp recipes also fetch the licences their archives leave out, pinned the same way. Luau and astcenc are built from source at pinned commits. Luau is the same release `mlua` runs, so the checker and the scripts' runtime are the same Luau. Change both together.

## Where programs look

The `glassdeck` CLI and the desktop app look in `GLASSDECK_NATIVE` first. Without it, they look in `../native` from their own folder, so a dev build in `target/debug` finds `target/native`, and then beside their own exe.

## Changing a wrapper

Each wrapper is a CMake project built by its `silopkg.py`, and its header in `src/` documents its C API. The status enum in each header has a copy, `Status`, in the crate that loads it, so change both together.

## Test

There are no tests in this folder. Tests elsewhere that need these libraries are ignored by default and look in `GLASSDECK_NATIVE` or `target/native`. Run them with `--ignored`.

```sh
cargo test -p glassdeck-slang -- --ignored
cargo test -p glassdeck-astc -- --ignored
```

`crates/glassdeck-messages/tests/luau.rs` skips when the Luau checker isn't built, and the desktop app's `lsp.rs` has an ignored test that runs `luau-lsp`.
