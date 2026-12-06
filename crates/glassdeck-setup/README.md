# glassdeck-setup

The keyboard work that the desktop app and the `glassdeck` CLI share, so both do it the same way and each can read the other's backups. It covers first-day setup, backups, flashing the key scanner and updating Glassdeck on the keyboard. It runs on the host and connects over USB to the key scanner (the RP2040) and to the keyboard's Linux board, through its stock bridge. Nothing in it prints. Long calls send progress as `Note`s and setup `Event`s, and each program shows them its own way.

Only one Glassdeck program on a PC uses the keyboard over USB at a time. `turn::Turn` holds a lock on `%APPDATA%\Glassdeck\keyboard-updates\keyboard.lock` until it's dropped. The CLI waits for the lock, and the app reports the keyboard as in use.

Setup can be interrupted and run again. Each keyboard gets a folder named after its USB serial, and setup works out what's done from the files in it. A step writes into `<name>.partial` and renames it only once it checks out. Each backup is one zip, checked before it's zipped and again when it's opened. The backups folder is `%APPDATA%\Glassdeck\backups` unless the user picks another.

## Limits

- Flashing the key scanner needs a backup of the same keyboard and refuses a `.uf2` with any block outside the firmware's first 15 MiB, which keeps it away from the factory calibration. [firmware/README.md](../../firmware/README.md) covers the rules and the commands.
- Reading the key scanner's flash goes through the RP2040 boot ROM, which needs the WinUSB driver installed with Zadig once per PC. Setup stops and lists the steps when it's missing.
- The stock bridge only moves files inside `/home`, and the stock system installs any `.ipk` left in `/home/root` as root. The crate only offers the day-one steps built on that (install a package, run the probe, take the backup), with no general upload, download or delete.
- An update keeps the running build and the one before it, so the keyboard can go back. Going back is never automatic, because glassdeckd, the app or the library may have to go back too.
- `build.rs` compiles littlefs from `firmware/littlefs` to read the settings partition inside a flash dump, so building the crate needs a C compiler.

## Testing

```sh
cargo test -p glassdeck-setup
```

The tests use fake USB connections and temporary folders, so they don't need a keyboard.
