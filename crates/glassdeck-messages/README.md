# glassdeck-messages

Reads a package's `bridge.luau`, which lists the messages its keyboard half and its host half send each other, and encodes and decodes those messages. Both halves use it. It has its own parser for the small part of Luau that `bridge.luau` uses, with no Luau library, so it builds for the keyboard too.

It also writes the Luau types each half's script sees for its messages, which the editors and the script checker use. How to write a `bridge.luau` is on the [docs site](https://tarehimself.github.io/glassdeck/).

## Testing

```sh
cargo test -p glassdeck-messages
```

`tests/luau.rs` checks the generated types with Luau's checker from `target/native`, and skips if it isn't built (see [native/README.md](../../native/README.md)).
