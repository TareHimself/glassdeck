# glassdeck-convert

Turns a video file into a background `.deck`. Host only. It knows nothing about where the input came from: importers such as glassdeck-wallpaper-engine pass their own id and title.

## API

| Item | Role |
|---|---|
| `video(source, out, details, settings)` | Copies the picture without re-encoding it if it meets the background spec (H.264 or HEVC at 1920x1080), else re-encodes it to HEVC. **Only the picture is kept**, so its sound and details such as its title or where it was filmed aren't shared |
| `spec_video(source, out, settings, cut, progress)` | The same for part of a video, as an MP4 |
| `Details` | Id and title |
| `video_format(file)` | A finished video's format, for `manifest.json` |
| `EncodeSettings` | Re-encode bitrate |
| `cache_dir()` | `%APPDATA%\Glassdeck\cache\wallpapers`, where streaming a wallpaper keeps the background it builds on first use |
| `video::{probe, duration, frame_at}` | A video's format, its length and the frame showing at a time |
| `video::{copy_picture, transcode}` | Copy a video's picture as it is, or re-encode the part `Cut` keeps to fill the panel |
| `video::{cover, Region}` | The `Region` of a picture that fills the panel without stretching |

## Platform

- Videos only work on Windows, through Media Foundation. The crate builds everywhere else too, and every video call there fails with "videos aren't supported on <os> yet".
