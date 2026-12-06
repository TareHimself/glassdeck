# glassdeck-capture

The host's Source and Encoder stages, and its end of the Link. glassdeckd uses it to play streams on the keyboard and to make the app's previews, and the CLI uses it for `glassdeck monitors` and `glassdeck record`. Windows only, as it's built on Direct3D 11, Media Foundation and Windows.Graphics.Capture.

A `SourceRequest` describes what to play, as tagged JSON. glassdeckd's source worker builds it with `sources::build` and runs it with `pipeline::run`, which writes every message from `StreamStart` to `StreamEnd` to a `StreamOut`. glassdeckd owns the Link and sends those messages on.

A source can be a monitor, mirrored live and encoded on the GPU through Media Foundation or on the CPU with openh264. It can also be an H.264 or HEVC MP4 or a video background `.deck`, both sent without re-encoding, or a Wallpaper Engine video item, converted to a `.deck` the first time and kept in `%APPDATA%\Glassdeck\cache\wallpapers`. Canvas backgrounds can't be streamed, because the keyboard draws them itself.

The `link` module is the sending end of the Link over one of glassdeck-proto's sessions, with clock sync for live streams. Its `Throttled` session slows any session down to a set rate, which glassdeckd uses to make a network Link behave like USB 2.0. Outside the pipeline, `capture_live` mirrors a single window and `audio_mute` mutes one process in the volume mixer. glassdeck-wallpaper-engine-stream uses both for Wallpaper Engine's window. `GpuEncoder` encodes D3D11 textures for frame sources outside this crate.

## Things to know

- `request_stop` and `request_keyframe` set flags for the whole process, so a process runs one source at a time. A program that runs one source after another calls `clear_stop_request` before the next one.
- The software encoder only makes H.264, and scaling a monitor down with `max_width` needs the GPU encoder.
- `seconds` only applies to monitors, and `sources::build` refuses it for any other source.
- The receiver refuses a check during a stream, so `Link::check` only works between streams.

## Testing

```sh
cargo test -p glassdeck-capture
cargo test -p glassdeck-capture -- --ignored
```

The ignored tests need a GPU, apart from one that needs `ffmpeg` on `PATH` instead. `bench_convert` is a benchmark, so run it with `--release -- --ignored --nocapture`.
