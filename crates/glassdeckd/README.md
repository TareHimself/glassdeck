# glassdeckd

The background program on your PC that sends everything to the keyboard. It keeps the keyboard showing the theme you last applied, runs the PC-side scripts of the packages in it, and streams your monitors to the keyboard and to the app's previews. Other programs can add their own streams with [glassdeck-stream](../glassdeck-stream). Windows only.

The [`glassdeck` CLI](../glassdeck) and the desktop app both go through its local HTTP API, whose types are in [glassdeck-api](../glassdeck-api).

The app keeps your library and themes. When you apply a theme, the app sends glassdeckd the whole theme, and glassdeckd keeps copies of only that theme's packages. That's enough to show the theme again when you log in, without the app open.

## Running it

```sh
glassdeckd run
glassdeckd run --keyboard 10.0.0.186:7878
glassdeckd install
glassdeckd uninstall
```

From the repo, `cargo run -p glassdeckd -- run` does the same as `glassdeckd run`. It connects over USB unless `--keyboard` names a network address. `install` adds `glassdeckd run --log` to your startup programs, and `uninstall` takes it out again. With `--log`, output goes to `%APPDATA%\Glassdeck\logs\glassdeckd.log` and the console closes.

Only one glassdeckd runs per user, and a second one exits with an error. The desktop app runs `glassdeckd run --log` from its own folder when none is running, and leaves it running when you close the app. To start it yourself, use your own terminal or the Start menu. If a packaged (MSIX) app starts it, glassdeckd exits, because Windows can redirect `%APPDATA%` to a private copy for anything that app starts.

To connect to the same address every time, write `%APPDATA%\Glassdeck\glassdeckd\config.json` like this example, with every field filled in (`null` means no speed limit). `--keyboard` still wins over the file.

```json
{ "format": 1, "keyboard": "10.0.0.186:7878", "link_mbytes_per_sec": null }
```

## Files

glassdeckd keeps its files in `%APPDATA%\Glassdeck`.

- `glassdeckd\api.json` has the API's port and token, both new each time glassdeckd starts.
- `theme.json` is the active theme, as the app last sent it.
- `glassdeckd\active\` holds the active theme's packages. Clients may read it, but only glassdeckd writes there.
- `glassdeckd\store\<id>.json` is what each package's scripts saved with `store`.
- `glassdeckd\blocked.json` lists blocked packages. A package made for an older API that crashes, here or on the keyboard, isn't run again until the package or the API changes.

## Testing

```sh
cargo test -p glassdeckd
```

`probe_serves_a_monitor_to_a_browser` is ignored because it needs a monitor, a GPU and a browser. It serves monitor 1 over WHEP at `http://127.0.0.1:8899` for two minutes. Check it in a browser, or with `apps/desktop/e2e/whep-probe.mjs`. Set `GLASSDECK_PROBE_CODEC=hevc` to send HEVC instead of the H.264 preview.

```sh
cargo test -p glassdeckd probe -- --ignored --nocapture
```
