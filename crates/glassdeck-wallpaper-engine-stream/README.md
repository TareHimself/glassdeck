# glassdeck-wallpaper-engine-stream

A program that attaches the `wallpaper-engine` stream to glassdeckd with [glassdeck-stream](../glassdeck-stream). The stream is whatever Wallpaper Engine shows on its lowest-numbered monitor, rendered by Wallpaper Engine itself, so it works for scenes and web wallpapers that can't become a background `.deck`. Windows only.

```sh
cargo run -p glassdeck-wallpaper-engine-stream --release
```

Then pick `wallpaper-engine` in the Stream card on the app's Overview and apply, or run `glassdeck bg stream:wallpaper-engine`. Wallpaper Engine has to be installed in a Steam library. The program attaches while Wallpaper Engine and glassdeckd are both running, and tries again every 5 s otherwise.

While someone watches the stream, it runs `wallpaper64.exe -control openWallpaper -playInWindow` to open the wallpaper in a window of its own at the panel's 1920x1080. The window sits off every monitor, and the program captures it and encodes it on the GPU. Choosing another wallpaper in Wallpaper Engine switches the stream within a couple of seconds. The stream is H.264 so the app can preview it, as glassdeckd can't re-encode another program's stream.

The keyboard has no speakers, and Wallpaper Engine's own mute skips windowed wallpapers, so the program mutes Wallpaper Engine's process in the volume mixer while it encodes. Ctrl+C, closing its console, signing out and shutting down all stop it properly, with the window closed and Wallpaper Engine unmuted first. Ending it from Task Manager can't do that, so Wallpaper Engine stays muted until you unmute it in the volume mixer.

```sh
cargo test -p glassdeck-wallpaper-engine-stream
```
