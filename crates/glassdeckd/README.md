# glassdeckd

The program that runs in the background on your PC and holds the Link to the keyboard. It keeps the keyboard showing the active theme, runs the `host.luau` of each package in that theme, and sends streams to the keyboard and to the app's previews. Other programs can add their own streams with [glassdeck-stream](../glassdeck-stream). Windows only.

The [`glassdeck` CLI](../glassdeck) and the desktop app both go through its local HTTP API, whose types are in [glassdeck-api](../glassdeck-api).

glassdeckd is a bridge. The app keeps the library and every theme, and sends the whole theme to glassdeckd when you apply it. glassdeckd stores copies of only the active theme's packages, which is enough to run their host halves and to show the theme again at login without the app.

## Running it

```sh
glassdeckd run
glassdeckd run --keyboard 10.0.0.186:7878
glassdeckd install
glassdeckd uninstall
```

From the repo, `cargo run -p glassdeckd -- run` does the same as `glassdeckd run`. It connects over USB unless `--keyboard` names a network address. `install` adds `glassdeckd run --log` to your startup programs, and `uninstall` takes it out again. With `--log`, output goes to `%APPDATA%\Glassdeck\glassdeckd\logs\glassdeckd.log` and the console closes.

Only one glassdeckd runs per user, and a second one exits with an error. Start it from your own terminal or the Start menu. If a packaged (MSIX) app starts it, glassdeckd exits, because Windows can redirect `%APPDATA%` to a private copy for anything that app starts.

`%APPDATA%\Glassdeck\glassdeckd\config.json` is optional. Without it, glassdeckd uses USB. If you write one, every field is required, including `link_mbytes_per_sec`, which can be `null` for no limit but can't be left out. `--keyboard` overrides `keyboard`.

```json
{ "format": 1, "keyboard": "10.0.0.186:7878", "link_mbytes_per_sec": null }
```

## Files

glassdeckd keeps its files in `%APPDATA%\Glassdeck`.

- `glassdeckd\api.json` has the API's port and token, both new each time glassdeckd starts.
- `theme.json` is the active theme, as the app last sent it.
- `glassdeckd\active\` holds the active theme's packages. Clients may read it, but only glassdeckd writes there.
- `glassdeckd\store\<id>.json` is each package's `store`.
- `glassdeckd\blocked.json` lists blocked packages. A package made for an older API that crashes, here or on the keyboard, isn't run again until the package or the API changes.

## Testing

```sh
cargo test -p glassdeckd
```

`probe_serves_a_monitor_to_a_browser` is ignored because it needs a monitor, a GPU and a browser. It serves monitor 1 over WHEP at `http://127.0.0.1:8899` for two minutes. Check it in a browser, or with `apps/desktop/e2e/whep-probe.mjs`. Set `GLASSDECK_PROBE_CODEC=hevc` to send HEVC instead of the H.264 preview.

```sh
cargo test -p glassdeckd probe -- --ignored --nocapture
```
