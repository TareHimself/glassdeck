# glassdeck-platform

The machine a program runs on, read the same way on every OS, so the script APIs built on it don't change when Glassdeck runs somewhere new. It runs on both sides. glassdeckd and the app use it on Windows, and the keyboard uses it on Linux through glassdeck-luau, for the scripts' `system` API and their time limit.

`LocalMachine` reads the CPU, memory, disks, network, uptime, GPU, battery, temperatures and OS details. Everything but the GPU, battery and temperatures comes from sysinfo on every OS. Those three come from each OS's own code. On Windows, GPU use comes from the same "GPU Engine" performance counters Task Manager shows, for the GPU with the most memory of its own. On Linux, including the keyboard, they come from `/sys`, such as the GPU's devfreq load and the thermal zones. Any other OS reports no GPU, battery or temperatures.

Three more modules only work on Windows for now. `media` reads what's playing and controls it, `audio` reads and sets the default speakers' volume and captures what they play, and `preferences` reads the user's regional format, like the clock and the temperature unit. On Linux and other OSes their calls return an error, and the keyboard gets the host's regional format over the Link instead.

`thread_cpu_time` returns the CPU time the calling thread has used, so script time limits don't count time spent waiting on a busy machine.

## Things to know

- What a machine doesn't report is `None` or empty, never a made-up value.
- CPU use and network rates are measured between two calls.
- Making a `LocalMachine` is slow on Windows, because it opens the performance counters, so make one and keep it.
- Windows only lets programs running as administrator read temperatures, so there are none on Windows.

## Testing

```sh
cargo test -p glassdeck-platform
```

Every OS's parsers build on every OS, so their tests run on any machine.
