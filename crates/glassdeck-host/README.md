# glassdeck-host

Runs the host half of a package, meaning its `options.luau` and its `host.luau`. Each `host.luau` runs in a Luau VM of its own. glassdeckd runs one host half for the background, the key effect and each widget of the active theme, and the desktop app runs them for its editor previews.

The Luau APIs `host.luau` gets are on the [docs site](https://tarehimself.github.io/glassdeck/). Their types are in `crates/glassdeck-luau/types/host.d.luau`.

`HostSide::start` takes a package's scripts, its `bridge.luau` and its files, and returns `None` when there's nothing to run. A package with options but no `host.luau` gets an implicit host, which forwards the options as they are to the keyboard's `script.on_options`.

## Running host sides

The crate doesn't run a loop of its own. Whoever runs a host side calls `run_timers` at the time `next_timer()` returns, and `run_answers` after the `Wake` callback fires for a finished `net` request or websocket message. An error from either means the script failed and should be stopped. The same caller collects what the script made with `take_messages`, `take_options` and `take_live`, and sends it over the Link. `deliver_message` passes in a message from the keyboard half, and `set_keyboard` is for when the keyboard comes or goes.

A host side uses `Rc` inside, so it stays on the thread that made it. `Services` holds the media controls, the audio tap and the stores, which every host side on that thread shares.

`Stores::kept_in(folder)` writes each package's `store` to `<id>.json` once it has gone 2 s without changing, and again when the stores are dropped. A file that can't be read as a store is moved aside to `.json.bad`, and the store starts empty. `Stores::in_memory()` is for previews, so editing a widget never touches what the running one saved.

## Testing

```sh
cargo test -p glassdeck-host
```

The `net` and websocket tests run against local servers on `127.0.0.1`, so they don't need the internet.
