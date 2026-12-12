# glassdeck-capture

Captures and encodes video on the PC, and sends it over the Link. glassdeckd uses it to play streams on the keyboard and to make the app's previews, and the CLI uses it for `glassdeck monitors` and `glassdeck record`. Windows only, because it's built on Direct3D 11, Media Foundation and Windows.Graphics.Capture.

It mirrors monitors live, encoding on the GPU or, for H.264 only, on the CPU. MP4s and video backgrounds go out as they are, without re-encoding. A Wallpaper Engine video item is converted the first time it plays and kept in `%APPDATA%\Glassdeck\cache\wallpapers`. Canvas and picture backgrounds can't be streamed, because the keyboard draws those itself.

## Testing

```sh
cargo test -p glassdeck-capture
cargo test -p glassdeck-capture -- --ignored
```

The ignored tests need a GPU, apart from one that needs `ffmpeg` on `PATH` instead. `bench_convert` is a benchmark, so run it with `--release -- --ignored --nocapture`.
