# glassdeck-platform

The machine a program runs on, through one interface on every OS, so the script APIs above it don't change when Glassdeck runs somewhere new.

| Item | What |
|---|---|
| `Machine` | What scripts' `system` reads: `cpu`, `memory`, `uptime`, `disks`, `network`, `gpu`, `battery`, `temperatures`, `info`. Usage and rates are measured between calls |
| `thread_cpu_time` | The CPU time the calling thread has used, so script time limits don't count waiting for a busy machine: `GetThreadTimes` on Windows, `CLOCK_THREAD_CPUTIME_ID` on Linux and macOS |
| `LocalMachine` | This machine. CPU, memory, disks, network and OS details come from sysinfo on every OS; GPU, battery and temperatures from the OS's own file |
| `windows/mod.rs` | GPU use from the "GPU Engine" performance counters (as Task Manager shows it) for the GPU with the most memory of its own, and its memory from DXGI; the power status. No temperatures: Windows only gives them to administrators |
| `linux.rs` | The keyboard and Linux PCs: the GPU's devfreq load and clock, `power_supply` batteries and thermal zones, all from /sys |
| `other.rs` | Any other OS, such as macOS, until it has a file: no GPU, battery or temperatures |
| `media` | `Media`: what's playing and its controls (`MediaAction`). One thread watches and carries out actions; `Media::nothing()` for a host that shows none |
| `preferences` | `Locale`: the user's language, 12 or 24-hour clock, °C or °F and decimal mark, and its text form for files and the renderer's environment. Windows reads them from the regional format |
| `audio` | The default speakers: `volume`, `set_volume`, `muted`, `set_muted`, and `listen`, which hears what they play |
| `windows/` | `mod.rs` for the machine; `media.rs`, Windows' media controls; `audio.rs`, WASAPI volume and loopback |
| `unsupported` | Media and speakers on Linux and other OSes for now: each call says they aren't available |
| `parse` | Every OS's formats turned into these types, tested on any machine |

**What a machine doesn't report is `None` or empty**, never a made-up value. Making a `LocalMachine` is slow on Windows (the counters), so make one and keep it.
