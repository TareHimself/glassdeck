# glassdeck-cef

Renders a web page off-screen with CEF (Chromium) and encodes it as a stream, for Wallpaper Engine web wallpapers. Nothing in the repo uses this crate, and CI leaves it out. It's Windows only.

## Building

```sh
cargo build -p glassdeck-cef
```

The build script runs `silo build` on the recipe in `cef/` through `uv`, with the silo version that `native/pyproject.toml` pins. Set `SILO` to a silo checkout to build with that instead. The recipe downloads Spotify's prebuilt CEF the first time. The script copies CEF's DLLs and data files into `target/<profile>/`, because CEF loads them from beside the program.

`glassdeck-cef` is a workspace member, so `cargo test --workspace` builds it too. Add `--exclude glassdeck-cef` if you don't have `uv` or don't want CEF downloaded.

## Using it in a program

Chromium starts your program again for its renderer and GPU processes. So call `helper_process_exit_code()` first thing in `main`, and exit with its code when it returns one.

Add `/DELAYLOAD:libcef.dll` to the program's link arguments in its build script, so `libcef.dll` only loads when a page is rendered.
