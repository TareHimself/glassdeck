# glassdeck-convert

Turns a video file or a web page folder into a background `.deck`. Host only, Windows only. It knows nothing about where the input came from: importers such as glassdeck-wallpaper-engine pass their own id and title.

## API

| Item | Role |
|---|---|
| `video(source, out, details, settings)` | Copies the picture without re-encoding it if it meets the background spec (H.264 or HEVC at 1920x1080), else re-encodes it to HEVC. **Only the picture is kept**, so its sound and details such as its title or where it was filmed aren't shared |
| `spec_video(source, out, settings, cut, progress)` | The same for part of a video, as an MP4 |
| `web(folder, entry, properties, out, details)` | Packs the whole folder under `web/`, with `entry` as the page to open |
| `Details` | Id, title, optional `Preview` |
| `preview_image(file)` | A picture as a `Preview`, drawn again without its hidden details |
| `video_format(file)` | A finished video's format, for `manifest.json` |
| `EncodeSettings` | Re-encode bitrate |
| `cache_dir()` | `%APPDATA%\Glassdeck\cache\wallpapers`, where streaming a wallpaper keeps the background it builds on first use |
| `video::{probe, copy_picture, transcode, cover}` | Media Foundation probe, copy and re-encode. `cover` crops to fill the panel |
| `web_media::{probe, plan, convert}` | Media inside web pages |

### Media in web pages

Videos must decode in hardware in CEF on the host and in WebKit on the keyboard.

- VP8 and VP9 (yuv420p, within the size limit) are kept, with any audio dropped.
- Any other video becomes VP9.
- Audio files become silence of the same length, so every file name the page refers to still exists.

## Platform

- Windows only: video uses Media Foundation.
- Web media conversion needs `ffmpeg` and `ffprobe` on `PATH`.
