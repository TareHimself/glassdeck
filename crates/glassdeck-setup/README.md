# glassdeck-setup

The keyboard code the desktop app and the `glassdeck` CLI share: first-day setup, backups, flashing the key scanner and updating Glassdeck on the keyboard. Both programs use it, so they do each job the same way and a backup made by one opens in the other. It runs on the PC and connects over USB to the key scanner (the RP2040), and through the stock bridge to the keyboard's Linux board.

If setup is interrupted, running it again carries on where it stopped. Backups go in `%APPDATA%\Glassdeck\backups` unless the user picks another folder.

## Limits

- Flashing the key scanner needs a backup of the same keyboard. It rejects a `.uf2` with any block outside the first 15 MiB of flash, which keeps the write away from the factory calibration. [firmware/README.md](../../firmware/README.md) has the rules and the commands.
- Reading the key scanner's flash goes through the RP2040 boot ROM, which needs the WinUSB driver installed with Zadig once per PC. When it's missing, setup stops and lists the steps.
- The stock bridge only moves files inside `/home`, and the stock system installs any `.ipk` left in `/home/root` as root. So the crate only offers the first-day steps built on that (install a package, run the probe, take the backup), with no general upload, download or delete.
- Going back to an earlier Glassdeck build is never automatic, because glassdeckd, the app or the library may have to go back too.

## Building and testing

`build.rs` compiles littlefs from `firmware/littlefs` to read the settings partition inside a flash dump, so building the crate needs a C compiler.

```sh
cargo test -p glassdeck-setup
```

The tests use fake USB connections and temporary folders, so they don't need a keyboard.
