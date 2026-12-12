# glassdeck-wallpaper-engine

Turns Wallpaper Engine video wallpapers that are already in your Steam workshop folder into background `.deck`s. Nothing is downloaded. It only runs on Windows, because it finds Steam through the registry and converts video with Media Foundation through glassdeck-convert.

```sh
cargo run -p glassdeck-wallpaper-engine -- list
cargo run -p glassdeck-wallpaper-engine -- import <workshop id or folder>
```

`list` prints each subscribed item with its type, and the reason for any that can't become a background. `import` takes a workshop id, or any folder with a `project.json` in it, and writes `background.com.wallpaperengine.<id>.deck` in the current folder unless you pass `--out`. It copies the video as it is when it already meets the background spec, and re-encodes it at `--mbps` when it doesn't. Show the result with `glassdeck bg <file>`.

Only video wallpapers convert. Scenes and web wallpapers only render inside Wallpaper Engine, so show them live with [glassdeck-wallpaper-engine-stream](../glassdeck-wallpaper-engine-stream) instead. Application wallpapers and presets aren't supported.

```sh
cargo test -p glassdeck-wallpaper-engine
```

The tests parse sample text kept in the tests, so they don't need Steam.
