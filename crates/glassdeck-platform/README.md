# glassdeck-platform

Reads the machine a program runs on through one API on every OS, so the script APIs built on it stay the same wherever Glassdeck runs. glassdeckd and the app use it on Windows, and the keyboard uses it on Linux.

Media controls, volume and the regional format only work on Windows. The keyboard gets your PC's regional format over the Link instead.

Windows only lets programs running as administrator read temperatures, so there are none on Windows.

## Testing

```sh
cargo test -p glassdeck-platform
```

Every OS's parsers build on every OS, so their tests run on any machine.
