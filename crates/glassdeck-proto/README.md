# glassdeck-proto

The two wire protocols. The Link runs between glassdeckd on the host and glassdeck-receiver on the keyboard, over USB, or over TCP when the receiver listens on a port instead, as its Windows build does. The compositor socket runs on the keyboard, between the receiver and glassdeck-gpu.

## The Link

Every message is an 8-byte header (a fixed first byte, the kind, two bytes of padding and the body's length), then a body of at most 8 MB (`MAX_BODY_LEN`). `Message` covers every kind, with `encode` and `Message::read_from`. On the keyboard, `step` runs each message through the receiver's session table and returns the action to take.

It carries streams (a later `StreamStart` switches source), clock sync, your PC's time and regional settings, the active theme with its options, messages between a package's two halves, and package files. On every connect the receiver sends its `Inventory`, and the host uploads the packages it lacks with `PutFile` and removes the ones the theme no longer uses.

The receiver opens each session with `Hello` and its `VERSION`, the Link's release plus its wire fingerprint as build metadata, like `0.1.0+ebfe497b`. The host only talks to a receiver with the same wire fingerprint, and `RELEASE` changes only at a release.

`the_wire_fingerprint_is_recorded` encodes a sample of every message kind and fails with the new `WIRE` value when the encoding changes, so a new kind needs a sample there too.

## Sessions

`Connection` carries one session's bytes in order, as a `TcpConnection` or a `UsbConnection`, and both pass the same tests. Call `wait_for_room` before you pick what to send, so nothing urgent queues behind something that isn't.

`UsbConnection` is the same code on both sides, with each side supplying its own pipes. It keeps 4 transfers of up to 64 KB going each way. USB doesn't signal when the other side stops reading, so a session ends once a send has had no transfer finish for 10 seconds.

## Compositor socket

One message per `SOCK_SEQPACKET` datagram, with a 4-byte header that starts with its own version byte. glassdeck-gpu registers its dma-buf buffers, passing each fd as `SCM_RIGHTS`, and presents them, and the receiver releases each one once it's replaced on screen. The receiver sends glassdeck-gpu key presses for key effects, plus what a canvas's host half sends its script, with `Data` at most 60 KB.

## Testing

```sh
cargo test -p glassdeck-proto
```

The USB tests run against a simulated cable in memory, so they need no keyboard.
