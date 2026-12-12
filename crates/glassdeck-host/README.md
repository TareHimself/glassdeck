# glassdeck-host

Runs a package's scripts that belong on your PC, `options.luau` and `host.luau`. glassdeckd runs them for everything in the active theme, and the desktop app runs them for its previews.

The Luau APIs that `host.luau` gets are on the [docs site](https://tarehimself.github.io/glassdeck/), and their types are in `crates/glassdeck-luau/types/host.d.luau`.

## Testing

```sh
cargo test -p glassdeck-host
```

The `net` and websocket tests run against local servers on `127.0.0.1`, so they don't need the internet.
