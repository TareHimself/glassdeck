# glassdeck-convert

Turns a video file into a background `.deck`. Host only, Windows only. It knows nothing about where the input came from: importers such as glassdeck-wallpaper-engine pass their own id and title.

## API

| Item | Role |
|---|---|
| `video(source, out, details, settings)` | Copies the picture without re-encoding it if it meets the background spec (H.264 or HEVC at 1920x1080), else re-encodes it to HEVC. **Only the picture is kept**, so its sound and details such as its title or where it was filmed aren't shared |
| `spec_video(source, out, settings, cut, progress)` | The same for part of a video, as an MP4 |
| `Details` | Id and title |
| `video_format(file)` | A finished video's format, for `manifest.json` |
| `EncodeSettings` | Re-encode bitrate |
| `cache_dir()` | `%APPDATA%\Glassdeck\cache\wallpapers`, where streaming a wallpaper keeps the background it builds on first use |
| `video::{probe, copy_picture, transcode, cover}` | Media Foundation probe, copy and re-encode. `cover` crops to fill the panel |

## Platform

- Windows only: video uses Media Foundation.
