# glassdeck-cef

Renders a web page off-screen with CEF (Chromium) and encodes it as a glassdeck-capture frame source. Nothing in the repo uses this crate, and CI leaves it out.

It's Windows only. CEF paints into shared Direct3D 11 textures, which go to glassdeck-capture's `GpuEncoder`. With `wallpaper_engine_init_script`, a Wallpaper Engine web wallpaper gets its user properties' defaults, and its audio and media hooks do nothing. `WebSource::with_background` serves a `.deck`'s entries to the page at `background://wallpaper/<entry>`.

## Building

```sh
cargo build -p glassdeck-cef
```

The build script runs `silo build` on the recipe in `cef/` through `uv`, with the silo version that `native/pyproject.toml` pins. Set `SILO` to a silo checkout to build with that instead. The recipe downloads Spotify's prebuilt CEF and builds its C++ wrapper, and after the first build the result comes from silo's store. The script copies CEF's DLLs and data files into `target/<profile>/`, because CEF loads them from beside the program.

`glassdeck-cef` is a workspace member, so `cargo test --workspace` builds it too. Add `--exclude glassdeck-cef` if you don't have `uv` or don't want CEF downloaded.

## Using it in a program

Call `helper_process_exit_code()` first thing in `main`, and exit with its code when it returns one. Chromium starts your program again for its renderer and GPU processes, marked by a `--type=` switch.

Add `/DELAYLOAD:libcef.dll` to the program's link arguments in its build script, so `libcef.dll` only loads when a page is rendered.
