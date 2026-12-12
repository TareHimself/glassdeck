# glassdeck-convert

Turns a video file into a background `.deck` on the PC. The CLI's `glassdeck convert`, the desktop app's video import and glassdeck-wallpaper-engine all use it.

```sh
glassdeck convert clip.mp4                 # writes background.local.converted.clip.deck here
glassdeck convert clip.mp4 --mbps 20 --out clip.deck
```

A video that's already H.264 or HEVC at 1920x1080 is copied as it is. Anything else, or a trimmed part of a video, is cropped and scaled to fill the screen and re-encoded to HEVC at `--mbps`, which needs an HEVC encoder on your PC.

Only the picture is kept. A video's sound and its details, such as its title or where it was filmed, don't end up in the `.deck`.

Videos only work on Windows, where Media Foundation reads and encodes them. The crate builds on other platforms, but every video call there fails.

## Testing

```sh
cargo test -p glassdeck-convert
```

The video tests only run on Windows. Elsewhere, only the crop maths is tested.
