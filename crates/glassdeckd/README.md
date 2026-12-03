# glassdeckd

The host daemon, and the one program that talks to the keyboard. It owns the Link, runs sources in worker processes, runs the host sides of the active theme's background and widgets, and serves the local HTTP API that the CLI and the desktop app use. Windows only.

```mermaid
flowchart LR
  clients[CLI, desktop app] -- HTTP + SSE --> api[api]
  api --> runner[runner]
  api --> host[module_host]
  api --> whep[whep] --> feeds[feeds]
  feeds -- preview workers --> w
  api --> active[active]
  runner -- spawns --> w[source workers]
  w -- localhost socket --> runner
  p[stream programs] -- stream protocol v1 --> attached[attached]
  attached --> runner
  attached --> whep
  runner --> link[link]
  host --> link
  link -- "Link, USB or TCP" --> k[keyboard]
```

## Modules

| Module | What it does |
|---|---|
| `link` | The Link to the keyboard: a reconnecting state machine (`step`), plus `Uplink`, its calls. Each keeps its own kind of data's rules, such as a widget's newest value replacing its unsent one. Its thread picks the most urgent message each time the session has room. Every 5 s, except during a stream, it checks that the keyboard still answers. When it can't connect, it waits longer before each try, up to 10 s, but tries straight away if the keyboard is plugged in. `LinkFeed` skips a worker's frames when the Link falls behind |
| `usb_link` | Says when Windows sees the keyboard plugged in. Drops data still arriving from the last USB session, starts a new one, and gives glassdeck-proto's `UsbConnection` nusb's pipes |
| `runner` | Runs at most one thing on the keyboard at a time: a source in a worker process, or an attached stream (`step` is the state table). Each start and stop has a number, so whoever sent one only hears about its own. A monitor's frames never wait for the Link: if it falls behind, they're skipped until a keyframe (`step_pace`). `StatusBoard` holds its status for waiters and publishes every change |
| `worker` | The worker side, run as `glassdeckd source`, because CEF can start only once per process |
| `module_host` | Runs the host side of the theme's background and of each widget through [glassdeck-host](../glassdeck-host). Restarts only what changed. One that fails, such as by taking too long while the PC is busy, starts again after 1 s, and waits longer each time it keeps failing, up to 60 s |
| `theme` | The active theme: checked against the installed packages, kept in `theme.json`, and turned into the keyboard's widget layout |
| `active` | glassdeckd's copies of the active theme's packages: each one's `.deck`, and the `.board` made from it for the keyboard, so it runs host sides and restores at login without the app. It works out each `.deck`'s content hash when it starts or takes one in |
| `blocked` | The packages that aren't run any more: made for an older API, and crashed here or on the keyboard. The keyboard and the API's clients are told when another one is |
| `feeds` | Who watches which source: the keyboard's own encoder feeds viewers of what it plays; any other watched source gets a preview worker until its last viewer leaves |
| `whep` | WebRTC previews (WHEP, over str0m): each session sends one source's encoded frames as RTP, with no re-encode |
| `api` | The axum server. Its routes and types live in [glassdeck-api](../glassdeck-api) |
| `error` | Maps failures to API error codes. A failure is marked where it happens (`bad_request`, `conflict`); unmarked ones are internal |
| `streams` | `StreamName`, the built-in monitor streams, and `Stream`: every stream a theme can show now |
| `attached` | Streams other programs attach over stream protocol v1 ([glassdeck-stream](../glassdeck-stream)). Each encodes only while watched (`step` is the state table); `VideoCheck` holds its video to the protocol |
| `config` | `Paths` and `config.json` |
| `system` | One instance per user, logging to a file, and starting at login |

## Files

| Path | What |
|---|---|
| `%APPDATA%\Glassdeck\glassdeckd\config.json` | Optional: the keyboard's address (`usb` when there's no file) and the Link's rate |
| `%APPDATA%\Glassdeck\theme.json` | The active theme, as the app last pushed it |
| `%APPDATA%\Glassdeck\glassdeckd\active\` | The active theme's `.deck`s only, with their `.board`s in `keyboard\`, and digests in `packages.json` |
| `%APPDATA%\Glassdeck\glassdeckd\store\` | Each package's `store`, as `<id>.json` |
| `%APPDATA%\Glassdeck\glassdeckd\blocked.json` | The blocked packages, each with the digest of its `.deck` and the error |
| `%APPDATA%\Glassdeck\glassdeckd\api.json` | The API's port, the stream port and the token |

## Run

```sh
glassdeckd run        # the keyboard over USB
glassdeckd run --keyboard 10.0.0.186:7878   # or over the network, as config.json's "keyboard" can also say
glassdeckd install     # start at login (runs with --log: output goes to %APPDATA%\Glassdeck\glassdeckd\logs\glassdeckd.log)
glassdeckd uninstall
```

## Test

`probe_serves_a_monitor_to_a_browser` (`whep`) is ignored: it needs a monitor, a GPU and a browser.

```sh
cargo test -p glassdeckd probe -- --ignored --nocapture
```
