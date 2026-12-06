# glassdeckd

The host's daemon. It owns the Link to the keyboard and keeps the keyboard showing the active theme. It also runs the `host.luau` of each package in that theme, and sends streams to the keyboard and to the app's previews. The [`glassdeck` CLI](../glassdeck) and the desktop app use its local HTTP API, whose types are in [glassdeck-api](../glassdeck-api). Windows only.

glassdeckd is a bridge. The app owns the library and every theme, and pushes the whole theme you apply with `PUT /theme`. glassdeckd keeps copies of only the active theme's packages, so it can run their host halves and show the theme again at login without the app.

## Running it

```sh
glassdeckd run
glassdeckd run --keyboard 10.0.0.186:7878
glassdeckd install
glassdeckd uninstall
```

From the repo, `cargo run -p glassdeckd -- run` does the same as `glassdeckd run`. It connects over USB unless `--keyboard` names a network address. `install` adds `glassdeckd run --log` to your startup programs, and `uninstall` takes it out again. With `--log`, output goes to `%APPDATA%\Glassdeck\glassdeckd\logs\glassdeckd.log` and the console closes. A log over 10 MB moves to `glassdeckd.log.old` when glassdeckd starts.

Only one glassdeckd runs per user, and a second one exits with an error. Start it from your own terminal or the Start menu. A program started by a packaged (MSIX) app is refused, because Windows can redirect its `%APPDATA%` to a private copy.

`%APPDATA%\Glassdeck\glassdeckd\config.json` is optional, and glassdeckd uses USB without it. If you write one, every field is required. `link_mbytes_per_sec` can be `null`, for no limit, but it can't be left out:

```json
{ "format": 1, "keyboard": "10.0.0.186:7878", "link_mbytes_per_sec": null }
```

`keyboard` is `"usb"` or an address, and `--keyboard` overrides it. With a network address and no file, the Link is held to about USB 2.0 speed (35 MB/s).

## Files

glassdeckd keeps its files in `%APPDATA%\Glassdeck`.

- `glassdeckd\api.json` has the API's port, the stream port and a token, new each time it starts. Every API request needs the token.
- `theme.json` is the active theme, as the app last pushed it.
- `glassdeckd\active\` holds the active theme's `.deck`s, with their `.board`s in `keyboard\` and their digests in `packages.json`. Clients may read it, but only glassdeckd writes there.
- `glassdeckd\store\<id>.json` is each package's `store`.
- `glassdeckd\blocked.json` lists blocked packages. A package made for an older API that crashes, here or on the keyboard, isn't run again until the package or the API changes.

## How it behaves

Each source runs in its own worker process, which glassdeckd starts as `glassdeckd source`. The keyboard plays one stream at a time. When the Link falls behind, a monitor's frames are dropped until the next keyframe instead of piling up. Other programs can attach their own streams with [glassdeck-stream](../glassdeck-stream).

When the keyboard stops answering, glassdeckd tries again after 1 s, then waits twice as long each time, up to 10 s. It also tries again as soon as the keyboard is plugged in. A host half that fails, often because the PC was busy and a call took too long, starts again after 1 s, doubling each time up to 60 s.

glassdeckd checks the monitors every 2 s, so a theme's monitor stream comes back after an unplug. It also passes changes to your time zone and Windows regional format on to the keyboard, checking once a minute.

## Testing

```sh
cargo test -p glassdeckd
```

`probe_serves_a_monitor_to_a_browser` is ignored, since it needs a monitor, a GPU and a browser. It serves monitor 1 over WHEP at `http://127.0.0.1:8899` for two minutes. Check it in a browser, or with `apps/desktop/e2e/whep-probe.mjs`. Set `GLASSDECK_PROBE_CODEC=hevc` to send HEVC instead of the H.264 preview.

```sh
cargo test -p glassdeckd probe -- --ignored --nocapture
```
