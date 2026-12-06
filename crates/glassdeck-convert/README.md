# glassdeck-convert

Turns a video file into a background `.deck`. Host only. The CLI's `glassdeck convert`, the desktop app's video import and glassdeck-wallpaper-engine use it, each passing its own id and title in `Details`.

```sh
glassdeck convert clip.mp4                 # writes background.local.converted.clip.deck here
glassdeck convert clip.mp4 --mbps 20 --out clip.deck
```

A video that already meets the background spec, H.264 or HEVC at 1920x1080, is copied without re-encoding. Anything else, or any trimmed part of a video, is re-encoded to HEVC at 1920x1080 with a keyframe every 2 seconds, cropped and scaled to fill the panel. `--mbps` (12 by default) is the bitrate for that re-encode, which needs an HEVC encoder on your PC.

Only the picture is kept. A video's sound and its details, such as its title or where it was filmed, don't end up in the `.deck`. The test checks this against `testdata/hidden-details.mp4`.

Videos only work on Windows, where Media Foundation reads and encodes them. The crate builds on other platforms too, but every video call there fails with "videos aren't supported on <os> yet".

`cache_dir()` is `%APPDATA%\Glassdeck\cache\wallpapers`, where glassdeck-capture keeps the background it builds the first time a wallpaper is streamed.

## Testing

```sh
cargo test -p glassdeck-convert
```

The video tests only run on Windows. Elsewhere, only the crop maths is tested.
