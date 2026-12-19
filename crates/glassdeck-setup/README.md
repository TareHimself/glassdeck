# glassdeck-setup

Sets up, backs up and updates the keyboard, and flashes its key scanner. The desktop app and the `glassdeck` CLI both use it, so they do each job the same way and a backup made by one opens in the other. Everything goes over USB.

If setup is interrupted, running it again carries on where it stopped. Backups go in `%APPDATA%\Glassdeck\backups` unless you pick another folder.

## Limits

- Flashing the key scanner needs a backup of the same keyboard. It rejects a `.uf2` that isn't Glassdeck's key scanner firmware, or that has any block outside the first 15 MiB of flash, which keeps the factory calibration safe. [firmware/README.md](../../firmware/README.md) has the rules and the commands.
- Reading the key scanner's flash goes through the RP2040 boot ROM, which needs the WinUSB driver installed with Zadig once per PC. When it's missing, setup stops and lists the steps.
- The stock keyboard's USB bridge can only move files inside `/home`, and the stock system installs any `.ipk` left in `/home/root` as root. So the crate uses the bridge only for the first-day steps (install a package, run the probe, take the backup), and has no general upload, download or delete.
- Going back to an earlier Glassdeck build is never automatic, because glassdeckd, the app or the library may have to go back too.

## Building and testing

`build.rs` compiles littlefs from `firmware/littlefs` to read the settings partition inside a flash dump, so building the crate needs a C compiler.

```sh
cargo test -p glassdeck-setup
```

The tests use fake USB connections and temporary folders, so they don't need a keyboard.
