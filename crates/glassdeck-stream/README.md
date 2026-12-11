# glassdeck-stream

Stream protocol v1, and a small client for it. A program uses it to attach a named stream to glassdeckd, so a theme can show it on the keyboard and the app can preview it. [glassdeck-wallpaper-engine-stream](../glassdeck-wallpaper-engine-stream) is one such program. The crate's only I/O is one TCP socket and reading `api.json`.

This program attaches a stream and encodes only while someone watches it:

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

`attach_local` reads the stream port and token from glassdeckd's `api.json`. glassdeckd sends `Activate` when someone starts watching the stream, whether that's the keyboard or a preview, and `Deactivate` once nobody does. `Sender` clones share one connection, so any thread can send frames. A still is a JPEG that previews show before any video arrives. Send a new one when the picture changes.

Every message starts with an 8-byte `Header`: the version (1), the message's `Kind`, two zero bytes and the body length as a little-endian `u32`. `Header::encode` and `Header::decode` write and read those bytes, and `Kind` has each kind's number. Bodies are at most 32 MiB. A frame is Annex B, with a sequence number, the capture time in the host's Unix microseconds and a keyframe flag.

## What glassdeckd refuses

- `Hello` has to arrive within 5 s of connecting.
- Names are lowercase letters, digits, `-` and `.`, up to 64 bytes. `none` and names starting with `monitor-` are taken, and so is any name already attached.
- Only `Mode::Live` works for now. glassdeckd refuses `Mode::Paced`.
- `StreamStart` has to use the codec from `Hello`, at most 2560x1440.
- The first frame after `StreamStart` or `Activate` has to be a keyframe, and sequence numbers and times can't go backwards. When they do, glassdeckd deactivates the stream and cuts off its watchers, but the program stays attached.

glassdeckd sends the program's own frames to previews without re-encoding them. The app can only preview an HEVC stream when its webview can decode HEVC, so use H.264 unless you need HEVC.

```sh
cargo test -p glassdeck-stream
```
