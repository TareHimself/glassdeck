# glassdeck-messages

A package's scripts on the keyboard and on your PC send each other messages, which its `bridge.luau` lists. This crate reads that file, and packs and unpacks the messages on both sides. It reads `bridge.luau` without a Luau library, so it also builds for the keyboard.

It also makes the Luau types for those messages, for the editors and the script checker. How to write a `bridge.luau` is on the [docs site](https://tarehimself.github.io/glassdeck/).

## Testing

```sh
cargo test -p glassdeck-messages
```

`tests/luau.rs` checks the generated types with Luau's checker from `target/native`, and skips if it isn't built (see [native/README.md](../../native/README.md)).
