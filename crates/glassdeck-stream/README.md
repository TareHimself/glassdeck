# glassdeck-stream

A client for glassdeckd's stream protocol. A program on your PC uses it to attach a named stream to glassdeckd, and then any theme can show that stream on the keyboard and the app can preview it. [glassdeck-wallpaper-engine-stream](../glassdeck-wallpaper-engine-stream) is one example.

You only have to encode while someone is watching.

```rust
use glassdeck_stream::{Codec, Control, Mode};

let (mut controls, sender) = glassdeck_stream::attach_local("my-stream", Mode::Live, Codec::H264)?;
sender.still(jpeg)?;
while let Some(control) = controls.recv()? {
    match control {
        Control::Activate => { /* send StreamStart, then frames starting with a keyframe */ }
        Control::Keyframe => { /* a new viewer joined: send a keyframe soon */ }
        Control::Deactivate => { /* send StreamEnd and stop encoding, but stay attached */ }
    }
}
```

`attach_local` gets the stream port and token from glassdeckd's `api.json`. You get `Activate` when the keyboard or a preview starts showing the stream, and `Deactivate` when the last one stops.

Send a still (a JPEG) when you attach, and again whenever the picture changes. Previews show it until video arrives.

Previews show your frames without re-encoding them, so the app can only preview HEVC if its webview can decode HEVC. Use H.264 unless you need HEVC.

```sh
cargo test -p glassdeck-stream
```
