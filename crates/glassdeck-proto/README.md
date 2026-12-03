# glassdeck-proto

The two wire protocols. Used on both sides.

| Protocol | Between | Transport |
|---|---|---|
| Link (crate root) | glassdeckd (host) and glassdeck-receiver (keyboard) | USB, or TCP for a stand-in |
| Compositor socket (`compositor`) | glassdeck-receiver and its renderer (glassdeck-gpu) | `SOCK_SEQPACKET`, dma-buf fds as `SCM_RIGHTS` |

## Link

Every message is an 8-byte header (a fixed first byte, kind, length) and a body of at most `MAX_BODY_LEN`. The receiver's first message is `Hello`, with its `VERSION`: the Link's release, then its wire fingerprint as build metadata (`0.1.0+d25f5097`). Senders talk only to the same fingerprint. A test keeps `WIRE` up to date from one sample of every message, and says the new value when the wire changes; bump `RELEASE` only at a release.

- `Message`: the enum of every message, with `encode()` and `Message::read_from(reader)`.
  - Streams: `StreamStart(StreamInfo)`, `Frame(Frame)`, `StreamEnd`. A later `StreamStart` switches source.
  - Clock sync: `ClockProbe`, `ClockReply`.
  - The PC's settings, on connect and when they change: `HostTime` (its clock and offset from UTC) and `HostLocale` (the user's regional settings, which scripts read as `locale`).
  - Backgrounds: `SelectBackground` (a package id), `BackgroundData` (the implicit host's options, MessagePack).
  - Widgets: `SetWidgets { widgets: Vec<WidgetSlot> }` (the layout; an instance's number is its place in it), then per instance `ModuleData` (the implicit host's options) and `ModuleResource` (a live resource).
  - Scripts: `ScriptMessage { to: ScriptTarget, kind: Kind, message, payload }`, a `bridge.luau` message either way. `ScriptTarget` is `Background` or `Widget(instance)`; `kind` and the payload's packing come from glassdeck-messages.
  - Packages: the keyboard sends `Inventory { packages }` (file name and digest) on every connect; the host uploads what it lacks with `PutFile` and deletes what the active theme no longer uses with `RemovePackages { names }`.
  - Files: `PutFile` pieces to a `FileTarget` (one variant, `Package(file name)`, a `<qualified id>.board`), answered by `PutDone` or `PutRefused`.
- `StreamInfo`: `Codec` (H.264 or HEVC), `Mode` (`Live` with a clock offset, or `Paced`), size.
- `SessionState` and `step(state, message)`: the receiver's state machine, returning the `Action` to take.
- Constants: `BUILT_IN_BACKGROUND` (`background.core.glassdeck.gradient`), `LARGE_FILE_BYTES`, `PACED_SEND_AHEAD_US`, `PACED_PLAYOUT_DELAY_US`.
- `unix_micros()`: wall clock, for frame times and clock sync.

## Sessions

- `connection::Connection`: one session's bytes, in order. A sender waits for room, then picks what to send, so nothing more urgent waits behind it. Closing it wakes anything that's waiting, and returns once nothing is still being transferred. `TcpConnection` and `UsbConnection` have to pass the same checks.
- `usb::UsbConnection`: a session over USB, the same on both sides. It keeps `IN_FLIGHT` transfers of up to `TRANSFER` bytes going each way. Each side gives it its own `SendPipe` and `ReceivePipe`. USB doesn't say when the other side closes its session, so it ends if a send is going and none has finished for 10 s. An older keyboard keeps reading after its session ends, so glassdeckd also checks that it still answers, except during a stream.

## Compositor socket

- `ToCompositor`: `Register(BufferLayout)` with the buffer's fd, `Present(BufferId)`, `ScriptMessage` (a `HostEvent` from the canvas's script to its host half).
- `FromCompositor`: `Registered`, `Refused`, `Released`, `Data` (the implicit host's options, at most `MAX_DATA_LEN`), `ScriptMessage` (a message from the host half, at most `MAX_SCRIPT_PAYLOAD_LEN`).

