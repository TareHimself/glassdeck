# glassdeck-capture

The Source and Encoder stages, plus the host's end of the Link. Host only, Windows only. glassdeckd runs each source in a worker process, and the CLI uses the local tools (`monitors`, `record`).

```mermaid
flowchart LR
  req[SourceRequest] --> b[sources::build] --> src[Source]
  src --> p[pipeline::run] --> out[StreamOut] --> l[Link owner<br/>glassdeckd]
```

## Sources

`sources::SourceRequest { play, seconds }` is the source as data (tagged JSON). The CLI sends it to glassdeckd, and the worker builds it with `sources::build`.

| `Play` | What | Timing | Encoder |
|---|---|---|---|
| `Monitor` | Mirror a monitor (Windows.Graphics.Capture) | Live | GPU (Media Foundation) or software (openh264) |
| `File` | An H.264 or HEVC MP4 | Paced | None, sent as it is |
| `Background` | A video background `.deck`, sent as it is | Paced | None |
| `Wallpaper` | A Wallpaper Engine video item, via its `.deck` (built on first use) | Paced | None, unless it has to be re-encoded first |

Canvas backgrounds can't be streamed. The keyboard draws them itself.

## Main types

- `pipeline::Source`: `Frames(Box<dyn FrameSource>)` (raw frames, encoded by the source) or `Encoded(Box<dyn EncodedSource>)` (already encoded).
- `pipeline::run(source, out)`: everything from `StreamStart` to `StreamEnd`, written to a `StreamOut`.
- `pipeline::{EncoderSettings, VideoCodec, Timing}`, `EncoderKind` (`Gpu` or `Software`).
- `pipeline::request_stop` / `stop_requested`: stop the running source.
- `link::Link`: the protocol over one of glassdeck-proto's sessions. `open`, `wait_for_room`, `send`, `sync_clock`, and `check`, which asks whether the receiver still answers. `connect_tcp` starts a TCP one, and `Throttled` slows any of them to a simulated USB 2.0 rate.
- `clock::{ClockSample, best_sample}`: clock offset from probes.
- `monitors::{enumerate, find, select, MonitorQuery}`: pick a monitor by index or name.
- `record::run`: record a monitor to a local file.
- `GpuEncoder`: encodes D3D11 textures, for frame sources outside this crate such as glassdeck-cef's.

## Platform

- Windows only: Direct3D 11, Media Foundation and Windows.Graphics.Capture. Scene sources mute Wallpaper Engine in the volume mixer while they run.

## Test

```sh
cargo test -p glassdeck-capture
cargo test -p glassdeck-capture -- --ignored
```

| Ignored test | Needs |
|---|---|
| `gpu::converter_produces_bt709_limited_range` | A GPU |
| `gpu::dropping_the_encoder_drains_every_submitted_frame` | A GPU |
| `gpu::scales_down_and_makes_a_keyframe_when_asked` | A GPU |
| `gpu::bench_convert` | A GPU; a benchmark, run with `--release -- --ignored --nocapture` |
| `play::a_loop_starts_one_frame_after_the_last_frame` | `ffmpeg` on `PATH` |
