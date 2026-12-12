# glassdeck-platform

Reads things like CPU load and memory the same way on Windows and on the keyboard's Linux, so scripts get the same `system` API on your PC and on the keyboard.

Media controls, volume and the regional format only work on Windows. The keyboard uses your PC's regional format, which glassdeckd sends it.

Windows only lets programs running as administrator read temperatures, so scripts get no temperatures on Windows.

## Testing

```sh
cargo test -p glassdeck-platform
```

Every OS's parsers build on every OS, so their tests run on any machine.
