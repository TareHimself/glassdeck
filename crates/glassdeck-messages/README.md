# glassdeck-messages

Reads a package's `bridge.luau`, where it lists the messages its keyboard half and its host half send each other. The host uses it to check and send messages, and the keyboard uses it to read them. There's no Luau library in it, so it builds for the keyboard too.

A `bridge.luau` holds only Luau types. Exported types are messages, and local types are shapes that messages can share:

```lua
type Track = { title: string, artist: string }
export type nowPlaying = KeyboardState<Track>
export type tapped = HostEvent<{ key: number }>
```

A `KeyboardState` goes to the keyboard, and only the latest one matters. A `KeyboardEvent` also goes to the keyboard, but every one arrives, in order. A `HostEvent` goes the other way, also every one in order.

Each message's number is its place in the file. Messages go over the wire without names or field tags, as flag bits followed by each field's value in order, so both ends have to read the same `bridge.luau`. They always do, since both halves come from the same package.

The crate also writes the Luau types each half sees, `bridge.on_<msg>` to hear a message and `host.bridge.<msg>` or `keyboard.bridge.<msg>` to send one. The editors and the script checker use those.

## Testing

```sh
cargo test -p glassdeck-messages
```

`tests/luau.rs` checks the generated types with Luau's checker from `target/native`, and skips if it isn't built (see [native/README.md](../../native/README.md)).
