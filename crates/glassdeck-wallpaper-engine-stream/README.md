# glassdeck-wallpaper-engine-stream

A program that attaches the `wallpaper-engine` stream to glassdeckd with [glassdeck-stream](../glassdeck-stream). The stream is whatever Wallpaper Engine shows on its lowest-numbered monitor, rendered by Wallpaper Engine itself, so it works for scenes and web wallpapers that can't become a background `.deck`. It needs Windows, with Wallpaper Engine installed in a Steam library.

```sh
cargo run -p glassdeck-wallpaper-engine-stream --release
```

Then pick `wallpaper-engine` in the Stream card on the app's Overview and press Apply to keyboard, or run `glassdeck bg stream:wallpaper-engine`. The program attaches once Wallpaper Engine and glassdeckd are both running, and keeps trying until they are.

While someone watches the stream, it opens the wallpaper in a window of its own at 1920x1080, off every monitor, and captures that. If you choose another wallpaper in Wallpaper Engine, the stream switches to it within a couple of seconds. The stream is H.264, so the app can preview it.

The keyboard has no speakers, so the program mutes Wallpaper Engine in the volume mixer while it encodes. Ctrl+C, closing its console, signing out and shutting down all stop it properly, closing the window and unmuting Wallpaper Engine first. Ending it from Task Manager skips that, so the off-screen window keeps playing and Wallpaper Engine stays muted until you unmute it in the volume mixer.

```sh
cargo test -p glassdeck-wallpaper-engine-stream
```
