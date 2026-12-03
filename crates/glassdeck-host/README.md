# glassdeck-host

A widget's or background's host half. `HostSide::start(sources, services)` runs `options.luau`, then `host.luau` in its own VM. With options but no `host.luau`, an implicit host forwards the options as they are, to the keyboard's `script.on_options`. glassdeckd runs one per package of the active theme; the desktop app runs one for the editor's preview.

## API

| Item | What it is |
|---|---|
| `Sources` | What a host side is made from: the two scripts, `bridge.luau`, the resource reader, the message limit, `print` and the `net` wake callback |
| `Services` | What every host side on a thread shares: `Media` (now playing and its controls) and the audio tap |
| `apply_options(chosen, changed)` | `script.on_options`, or the implicit host's forward |
| `set_keyboard(connected)` | The keyboard came or went: `keyboard.connected()` follows it and `script.on_keyboard` hears each change |
| `take_options()` | The implicit host's options since the last call, latest only |
| `take_messages()`, `deliver_message(message, payload)` | `bridge` messages to and from the keyboard half |
| `take_live()` | Live resources made since the last call |
| `run_timers(now)`, `next_timer()` | `every` callbacks |
| `run_answers()` | Resumes callbacks whose `net` answers have arrived |

## Luau APIs

`host.luau` gets the shared ones from glassdeck-luau (`script.on_options`, `bridge.on_<msg>`, `color`, `json`, `every`, `any`, `system`) and these host-only ones:

| Global | Module | What it does |
|---|---|---|
| `keyboard` | | `keyboard.bridge.<msg>(value)` sends to the keyboard half; `keyboard.resources.<path>` and `keyboard.resource(name)`, its files; `keyboard.connected()` |
| `script` | | `script.on_keyboard(fn(connected))`: the keyboard came or went. Not called at start; a script starts as if it's there |
| `script` | | `script.resources.<path>` and `script.resource(name)`: this half's files, which stay on the host |
| `live`, `image` | `api` | Live resources for the keyboard half; image fitting so the keyboard only decodes small PNGs |
| `media` | `api` | `media.current()`, and `play_pause()`, `next()` and `previous()`, through glassdeck-platform's `Media`. A control is an error when nothing is playing |
| `audio` | `audio` | `audio.bands(n)`: loudness per band of what the speakers play (the FFT here; the listening in glassdeck-platform). Capture starts on first use. `audio.volume()`, `set_volume(level)`, `muted()`, `set_muted(muted)` for the default speakers |
| `store` | `store` | `store.get(key)`, `store.set(key, value)`: JSON values by key, up to 1 MB a package, shared by its copies. `Stores::kept_in(folder)` writes each package's to `<id>.json` 2 s after it settles and when dropped (a damaged file goes to `.bad`); `Stores::in_memory()` for previews |
| `net.websocket` | `websocket` | `net.websocket(url, { headers })`: a live `ws://` or `wss://` connection with `on_message`, `on_close`, `send` and `close`. A thread per socket reads and writes; what it hears runs on the script's thread at `run_answers`. Up to 8 per host side, 4 MB in and 1 MB out; closed when the host side stops (tungstenite, rustls) |
| `net` | `net` | `get`, `request`, `all`: HTTP and HTTPS to anywhere. It follows up to 10 redirects. To another site, they don't take headers that could be a password or key, or resend a body. The calling callback waits for the answer |

Types: `crates/glassdeck-luau/types/host.d.luau`.
