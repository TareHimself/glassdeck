# glassdeck-luau

The Luau core both halves share: glassdeck-host runs host halves, and glassdeck-widget and glassdeck-gpu run keyboard halves. Used on both sides.

```mermaid
flowchart LR
  h[host.luau<br/>glassdeckd] -- "keyboard.bridge.x(), packed by position" --> L[Link] -- "bridge.on_x" --> k[keyboard.luau<br/>receiver / glassdeck-gpu]
```

## API

| Item | Role |
|---|---|
| `Vm` | One instance's VM: `new`, `install_print`, `seal` (read-only globals), `load`, `call`, `run_due_timers`, `next_timer`, `used_memory` |
| `standard` | The one list of Luau's own functions that scripts get, and types made from it. The rest are removed, and tests fail if Luau adds any. Long `string.find`, `string.split` and `table.sort` calls are replaced, because Luau's can't be stopped in time |
| `Vm::every_function` | The `script.every(seconds, fn)` timer, in `keyboard.luau` and `host.luau`. A script can have up to 64, and each repeats until the script stops |
| `CALL_LIMIT` | Any call into a script may use 100 ms of CPU time, or it is stopped. Waiting for a busy machine doesn't count: past 100 ms on the clock, the thread's CPU time (`glassdeck_platform::thread_cpu_time`) decides. **A built-in or API call can't be stopped while it runs**, so each must be quick whatever it's given |
| `encode` / `decode` | Plain Luau data to and from MessagePack, which the implicit host forwards options in. They, `json` and messages refuse a value over 4 MB, counting a table each time it's used |
| `messages` | `bridge`: `ScriptMessages::install` gives a half `bridge.on_<msg>` and `<other half>.bridge.<msg>`, checks each value against its shape and packs it; `take_sent`, `deliver`. With `Sending::Nothing` a script has no `host` global, and won't start if `bridge.luau` has messages for `host.luau` |
| `keyboard` | What every `keyboard.luau` gets: `install_keyboard_globals` (the shared globals, `system` and `drift`) and `keyboard_script` (`script.every`). `Keys` gives the scripts that hear presses `script.keys` and `script.on_key`, in panel pixels; key presses stay on the keyboard, so those scripts send nothing |
| `events` | `script.on_<event>`, the same for every kind of script: `Event`, `install_events`, and `deliver_options` for the keyboard half's `script.on_options` |
| `waiting` | Callbacks that can wait, as coroutines: `Vm::allow_waiting`, `Vm::run`, `Vm::resume_answered`, `Waits` (used by `net`) |
| `json` | `json.decode`, `json.encode` |
| `shared` | What every script gets, in either half: `color` (`hex`, `rgb`, `hsv`, gradients), `format` (`bytes`, 1024 per step; `duration`; `percent`), `ease` (curves for t from 0 to 1) and `locale` (the PC user's regional settings, read live; each program says what they are with `set_locale`): `install_shared` |
| `options` | `options.luau`: `OptionsScript` (`first_pass`, `run`), `Panel`, `Item`, `OptionItem`, `Kind`, `OptionValue`, `Values`, `Resolved` |
| `Panel::definitions` | Makes the definitions that type `current` and `script.on_options` for the checker |
| `placement` | Where widgets sit on the panel: `PANEL`, `Placement`, `PlacedWidget`, and `check_widgets` for the rules a layout must keep. An instance's number is its place in the list, on both sides |
| Resource handles | `script.resources.<path>`, `keyboard.resources` (on the host) and `live.resource(name)` give an opaque handle: `PackageResources`, `ResourceRef`, `LiveName`, `resource_of`, `MAX_LIVE_RESOURCE_BYTES` |
| `system` | The machine the script runs on, in both halves: `system.cpu()`, `memory()`, `uptime()`, `disks()`, `network()`, `gpu()`, `battery()`, `temperatures()` and `info()`, read through glassdeck-platform: `system_api` |

`types/` holds the Luau type definitions for the script APIs (`shared`, `common`, `drawing`, `host`, `keyboard`, `keys`, `widget`, `script-effect`, `shader-script`, `canvas`, `shader-effect`, `forwarded-options`, `options-api`, `bridge-api`). glassdeck-luau-check and glassdeck-messages include them, and glassdeck-docs reads them for the API reference, which needs a comment above every item.

Every `keyboard.luau` has the same base, and each kind adds its own part. `script` is `OptionsEvent` (the options, empty when `host.luau` takes them), then `Keyboard` (`every`), then `Keys` (`keys`, `on_key`) for the kinds that hear presses, then the kind's own callbacks:

| Kind | `script` |
|---|---|
| Widget | `Widget extends Keyboard` |
| Script effect | `ScriptEffect extends Keys` |
| Shader effect | `ShaderEffect extends Keys` |
| Canvas | `Canvas extends Keys` |

They're extern types that extend each other rather than `A & B & C`, because luau-lsp drops the docs of fields reached through `&`.

## Platform

Portable. `mlua` builds Luau from source, so no native libraries are needed.
