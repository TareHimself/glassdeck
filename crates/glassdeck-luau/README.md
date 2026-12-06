# glassdeck-luau

The Luau runtime every Glassdeck script runs in. On the host, glassdeck-host runs `options.luau` and `host.luau` with it, for glassdeckd and the app's previews. On the keyboard, glassdeck-widget runs widgets and script key effects with it, and glassdeck-gpu runs the `keyboard.luau` beside a canvas or shader effect. It builds Luau from source through `mlua`, so it needs no native libraries.

It holds what every script shares: the VM and its limits, `script.every` timers, the `bridge` between a package's two halves, `script.on_<event>`, options, and the globals all scripts get. What scripts can call is documented on the [docs site](https://tarehimself.github.io/glassdeck/).

The API's types are in `types/*.d.luau`. glassdeck-luau-check checks scripts against them, glassdeck-messages builds each half's bridge types from `bridge-api.d.luau`, and glassdeck-docs builds the docs site's reference from them.

On the keyboard, `os.time()` and `os.date()` follow your PC's clock and time zone once the host has sent them, as the keyboard has no clock of its own to keep.

## Limits

- Each call into a script may use 100 ms of CPU time (`CALL_LIMIT`) before it's stopped with an error. Time spent waiting for a busy machine doesn't count. Once 100 ms pass on the clock, the thread's CPU time is checked instead. Running out of time isn't a crash (`is_crash`), so it never gets a package blocked.
- A built-in or API function can't be stopped while it runs, so each one has to be quick whatever it's passed. Luau's own `string.find`, `string.split` and `table.sort` are replaced for that reason, as they never check the time.
- Each script has 64 MB of memory (`MEMORY_LIMIT`) and up to 64 `script.every` timers, which repeat until the script stops.
- A value copied in or out of a script, as JSON, MessagePack or a bridge message, can be at most 4 MB, counting a table again each time it's used.

## Changing the API

- Scripts get only the Luau globals listed in `src/standard.rs`. Everything else is removed, and a test fails when a new Luau adds a global, so nothing reaches scripts by accident.
- Every item in `types/` needs a comment above it, as that comment becomes its docs. glassdeck-docs fails its test otherwise.
- Each kind of `keyboard.luau` has its own `script` type, built on `Keyboard`, or on `Keys` (which extends `Keyboard`) for the kinds that get key presses. They're extern types that extend each other rather than `A & B`, because luau-lsp drops the docs of fields reached through `&`.
- Any change to a type file changes the API fingerprint, and glassdeck-slang's tests fail until it's recorded. See [glassdeck-package](../glassdeck-package/README.md#versions).

## Testing

```sh
cargo test -p glassdeck-luau
```
