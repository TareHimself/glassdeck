# glassdeck-platform

The machine a program runs on, through one interface on every OS, so the script APIs above it don't change when Glassdeck runs somewhere new.

| Item | What |
|---|---|
| `Machine` | What scripts' `system` reads: `cpu`, `memory`, `uptime`, `disks`, `network`, `gpu`, `battery`, `temperatures`, `info`. Usage and rates are measured between calls |
| `LocalMachine` | This machine. CPU, memory, disks, network and OS details come from sysinfo on every OS; GPU, battery and temperatures from the OS's own file |
| `windows.rs` | GPU use from the "GPU Engine" performance counters (as Task Manager shows it) for the GPU with the most memory of its own, and its memory from DXGI; the power status. No temperatures: Windows only gives them to administrators |
| `linux.rs` | The keyboard and Linux PCs: the GPU's devfreq load and clock, `power_supply` batteries and thermal zones, all from /sys |
| `other.rs` | Any other OS, such as macOS, until it has a file: no GPU, battery or temperatures |
| `parse` | Every OS's formats turned into these types, tested on any machine |

**What a machine doesn't report is `None` or empty**, never a made-up value. Making a `LocalMachine` is slow on Windows (the counters), so make one and keep it.
