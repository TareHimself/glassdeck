# Key scanner firmware

The firmware for the keyboard's RP2040, the chip that reads the 160 Hall-effect sensors and is the USB keyboard. It began as a Rust port of Keyglass's C firmware (`keyboard/firmware`) that behaved exactly like it, known C bugs included. Since then we fix those bugs one at a time: the list is on the Relay page "Key scanner firmware: bugs inherited from Keyglass". It reports `glassdeck-scanner 0.0.1+<commit>`: the release (which changes only when one is made), then the commit it was built from, with `-changed` if its code had uncommitted edits. It has run a keyboard since 2 Dec 2026, after the same checks passed with Keyglass's own build: every key, the calibration unchanged, and key state sent the moment it changes.

| Path | What's in it |
|---|---|
| `src/main.rs` | Boot and the main loop, in the stock firmware's order |
| `src/board.rs` | Pins and the sensor sweep |
| `src/usb.rs` | USB: keyboard, command interface, serial port, with the stock descriptors |
| `src/link.rs` | Serial link to the keyboard's Linux side |
| `src/storage.rs`, `src/lfs_glue.c` | Settings in flash; the factory calibration is read-only |
| `src/recovery.rs` | Three crashes in a row reboot into the USB boot ROM |
| `memory.x` | Keeps the image below the calibration partition at `0xF00000` |
| `littlefs/` | littlefs v2.9.3, the stock version (vendored) |

The logic lives in `crates/glassdeck-scanner-dsp`, and the wire formats in `crates/glassdeck-scanner-proto`.

## Tests

```sh
cargo test -p glassdeck-scanner-dsp -p glassdeck-scanner-proto
```

`crates/glassdeck-scanner-proto/vectors/` holds the stock byte formats (serial link, USB commands and descriptors, keymaps), which the keyboard's software and Keyglass's tools rely on. `crates/glassdeck-scanner-dsp/snapshots/` holds a hash of every scan's outputs and state for generated typing. They began as Keyglass's C output. After a deliberate behaviour change, re-record them and commit them with the change:

```sh
UPDATE_SNAPSHOTS=1 cargo test -p glassdeck-scanner-dsp
```

## Build

```sh
sh firmware/build.sh
```

This needs Docker, because littlefs is C and needs an Arm C compiler. Output: `firmware/target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2`.

## Flash a keyboard

`glassdeck scanner flash` only runs with a complete backup of the same keyboard. It reads the keyboard's factory calibration before writing anything, and stops if that doesn't match the backup. The calibration can't be remade, so never skip the backup, and keep a copy off this PC.

It also refuses a `.uf2` that isn't ordinary RP2040 firmware, or has any block outside the firmware's part of flash (below 15 MiB). That includes programs that run from RAM, such as `flash_nuke.uf2`. It writes through the same USB connection it checked the calibration on, reading each sector back, instead of copying the file to a drive. **It can't tell what firmware does once it's running, so only flash firmware you trust.** Copying a `.uf2` onto the RPI-RP2 drive skips all these checks, so don't.

### Once per Windows PC: the boot ROM driver

The backup reads flash through the RP2040 boot ROM's USB interface (PICOBOOT, as picotool does). Windows has no driver for it, and the device only appears while a chip is in boot mode.

1. Put the keyboard in boot mode. A drive called RPI-RP2 appears.
   ```powershell
   glassdeck scanner bootloader
   ```
2. Run [Zadig](https://zadig.akeo.ie). Choose **Options > List All Devices**, pick **RP2 Boot (Interface 1)**, choose **WinUSB**, and click **Install**.
3. Unplug and replug the keyboard so it starts its firmware again.

### Every flash

1. Back up to a new folder:
   ```powershell
   glassdeck scanner backup D:\keyboard-backups\stock
   ```
   This saves the settings (keymap, profiles, runtime state, press-refinement model) into `settings/`. It then reboots into the boot ROM and saves all 16 MiB of flash as `flash.bin`, which holds the stock firmware and the settings partition. It also saves the factory calibration beside the dump, checks the whole folder, and reboots the keyboard back into its firmware. `manifest.txt` is written last; a folder without it is unfinished.
2. Flash:
   ```powershell
   glassdeck scanner flash firmware\target\thumbv6m-none-eabi\release\glassdeck-scanner.uf2 --backup D:\keyboard-backups\stock
   ```
3. Check that it's running:
   ```powershell
   glassdeck scanner version
   ```

`glassdeck scanner check-backup <backup>` checks the key scanner's part of a backup without touching the keyboard.

Everywhere a command takes a backup, it can be this folder, a zip the app or `glassdeck backup create` saved, or a zip or folder of a whole-keyboard backup.

### Back to stock

```powershell
glassdeck scanner restore --backup D:\keyboard-backups\stock
```

This puts the backup's firmware back. It checks the keyboard's calibration matches the backup first, rewrites only the 4 KiB sectors that differ, reads each one back, then reboots. It works from the running firmware or from the boot ROM, for example after a crash loop. The settings partition is left alone unless you add `--settings`, which also puts back the backup's keymap, profiles and rest references.

Both ways were tried on a keyboard on 2 Dec 2026: from Keyglass's firmware, and from the boot ROM after the crash drill. Each time, a full read of the flash afterwards matched the backup byte for byte.

### Crash drill

`sh firmware/build.sh --features crash-drill` builds an image that crashes at every start. Flashed, it should end in the boot ROM (the RPI-RP2 drive) by its third start, without anyone pressing a button. Then run `restore`. The drill build overwrites `glassdeck-scanner.uf2`, so build again without the feature before flashing the real firmware.

### If the calibration is lost

```powershell
glassdeck scanner restore-calibration --backup D:\keyboard-backups\stock --save-current D:\flash-now.bin
```

This puts the backup's whole settings partition back, so the keymap, profiles and rest references go back too. **It hasn't been tried on a keyboard.**

1. It only goes on if the running firmware's USB serial is the backup's.
2. It saves all 16 MiB of flash to a new file.
3. It stops if the keyboard's calibration still loads, whether or not it's the backup's.
4. It rewrites the sectors that differ, reads the whole partition back, and checks that it matches the backup.

The boot ROM can't say which keyboard it is, so every command that reboots into it only uses the one on the same USB port, and stops if it isn't there. If you used a reset button, plug the keyboard back in without pressing it. If its firmware doesn't start (for example, the whole flash was erased), **unplug any other RP2040** and add `--put-firmware-back`. This saves the flash, stops if a calibration still loads, then puts the backup's firmware back and starts it to check the serial. It checks the calibration again before it writes the partition. On another board, this would replace its firmware but not its settings partition, though the firmware may change that when it starts. The saved file has what was there before.

### If something goes wrong

| Problem | What to do |
|---|---|
| `backup` fails at "claiming the boot ROM's PICOBOOT interface" | The driver isn't installed. The keyboard is in boot mode right now, so do step 2 of the driver setup, replug, and back up again into a new folder. A backup never reuses a folder. |
| `flash` says another RP2040 is in its boot ROM | Unplug the other board. If it's this keyboard, replug it so it starts its firmware. |
| `flash` says the calibration doesn't match | The backup is of a different keyboard. Back up this one first. |
| The new firmware crashes | After three crashes in a row it reboots into the boot ROM by itself. Run `restore`. |
| `flash` or `restore` says the calibration can't be read | See [If the calibration is lost](#if-the-calibration-is-lost). |
| The new firmware misbehaves | `glassdeck scanner restore --backup <folder>` puts stock back. |
