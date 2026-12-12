# glassdeck-proto

Glassdeck's two wire protocols. The Link runs between glassdeckd on your PC and glassdeck-receiver on the keyboard, over USB, or over TCP when the receiver listens on a port instead, as its Windows build does. The compositor socket stays on the keyboard, between the receiver and glassdeck-gpu.

The Link's version carries a fingerprint of its encoding, and glassdeckd drops a receiver whose fingerprint differs from its own. When you change how a message encodes, `the_wire_fingerprint_is_recorded` fails and prints the new `WIRE` value to put in. A new kind of message also needs a sample in that test.

## Testing

```sh
cargo test -p glassdeck-proto
```

The USB tests run against a simulated cable in memory, so they need no keyboard.
