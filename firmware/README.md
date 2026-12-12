# Key scanner firmware

Firmware for the keyboard's RP2040, the chip that reads the 160 Hall-effect sensors and shows up on your PC as the USB keyboard. It's written in Rust, ported from Keyglass's C firmware. It reports its version as `glassdeck-scanner 0.0.1+<commit>`, with `-changed` after the commit if the firmware's code had uncommitted edits when it was built.

This folder has the parts tied to the board, such as the sensor sweep, USB and the serial link to the keyboard's Linux side. The key logic is in `crates/glassdeck-scanner-dsp`, the wire formats are in `crates/glassdeck-scanner-proto` and the USB device is in `crates/glassdeck-scanner-usb`, so all three can be tested on your PC.

## The calibration at the end of flash

The key scanner has 16 MiB of flash. The last 1 MiB, from `0xF00000`, is a littlefs partition with the keymap, profiles and other settings, and the factory calibration of this keyboard's sensors. The calibration is different on every board and can't be remade. If it's erased or overwritten, the only way back is a backup of that same keyboard.

The firmware never writes the calibration files, and `memory.x` ends the image at `0xF00000`, so a build that grows too big fails to link instead of running into the partition.

The RP2040's boot ROM writes each block of a `.uf2` wherever the block points, so a bad file can overwrite the calibration or run from RAM and erase the whole flash. Never copy a `.uf2` onto the RPI-RP2 drive yourself, and never flash one you don't know, such as `flash_nuke.uf2`. Use `glassdeck scanner flash`, which only runs with a complete backup of the same keyboard. It reads the keyboard's calibration before writing anything and stops if it doesn't match the backup. It also refuses a `.uf2` that isn't ordinary RP2040 firmware or has a block outside the first 15 MiB, and it writes through the USB connection it checked, reading each sector back. It can't check what a firmware does once it runs, so only flash firmware you built or trust.

Keep a copy of every backup somewhere other than this PC.

## Build

```sh
sh firmware/build.sh
```

The build runs in Docker, because littlefs is C and needs an Arm C compiler. The output is `firmware/target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2`. Extra arguments go to `cargo build`. `--features profile` adds a sampling profiler that sends where the CPU spends its time over the USB serial port while a program has the port open.

## Test

```sh
cargo test -p glassdeck-scanner-dsp -p glassdeck-scanner-proto -p glassdeck-scanner-usb
```

The USB tests plug the device into a pretend PC that enumerates it the way Windows does, through a pretend RP2040 USB controller. They catch a descriptor the PC can't get or an interface that moved, but not a fault in the RP2040's own USB driver.

`crates/glassdeck-scanner-proto/vectors/` holds the stock byte formats for the serial link, the USB commands, the HID report and Microsoft OS 2.0 descriptors, and keymaps. The keyboard's Linux side and Keyglass's tools only work with these exact bytes. `crates/glassdeck-scanner-dsp/snapshots/` holds a hash of every scan's outputs and state for generated typing. After a deliberate change in behaviour, record them again and commit them with the change:

```sh
UPDATE_SNAPSHOTS=1 cargo test -p glassdeck-scanner-dsp
```

## Flash a keyboard

### Once per Windows PC: the boot ROM driver

Backups read the flash through the boot ROM's USB interface (PICOBOOT, the one picotool uses). Windows has no driver for it, and it only appears while the chip is in boot mode.

1. Put the keyboard in boot mode. A drive called RPI-RP2 appears.
   ```powershell
   glassdeck scanner bootloader
   ```
2. Run [Zadig](https://zadig.akeo.ie). Choose **Options > List All Devices**, pick **RP2 Boot (Interface 1)**, choose **WinUSB**, and click **Install**.
3. Unplug the keyboard and plug it back in so it starts its firmware again.

### Every flash

1. Back up to a new folder. The command refuses a folder that already exists.
   ```powershell
   glassdeck scanner backup D:\keyboard-backups\stock
   ```
   It saves the settings into `settings/`, then reboots into the boot ROM and saves all 16 MiB of flash as `flash.bin` and the factory calibration beside it. It checks the folder and reboots the keyboard into its firmware. `manifest.txt` is written last, so a folder without it is unfinished.
2. Flash the firmware, naming that backup.
   ```powershell
   glassdeck scanner flash firmware\target\thumbv6m-none-eabi\release\glassdeck-scanner.uf2 --backup D:\keyboard-backups\stock
   ```
3. Check that it's running.
   ```powershell
   glassdeck scanner version
   ```

`glassdeck scanner check-backup <backup>` checks the key scanner's part of a backup without touching the keyboard. Any command that takes a backup accepts this folder, a zip the app or `glassdeck backup create` saved, or a whole-keyboard backup as a zip or folder.

### Back to stock

```powershell
glassdeck scanner restore --backup D:\keyboard-backups\stock
```

This puts the backup's firmware back. It checks that the keyboard's calibration matches the backup, rewrites only the 4 KiB sectors that differ, reads each one back and reboots. It works from the running firmware or from the boot ROM, for example after a crash loop. The settings partition stays as it is unless you add `--settings`, which also puts back the backup's keymap, profiles and rest references. Without `--settings`, it refuses if the keymap in flash is one the stock firmware can't read.

### Crash drill

The firmware counts crashes in a watchdog register. After three in a row it reboots into the boot ROM by itself, so a broken build can be replaced without opening the keyboard. `flash` and `restore` both work from there. Ten seconds of normal running clears the count.

What crashed last stays in flash. `glassdeck scanner version` prints it, and the app's Keyboard page shows it, with a Restart key scanner button while the scanner waits in its boot ROM. Putting stock back with `restore` clears it.

`sh firmware/build.sh --features crash-drill` builds an image that crashes at every start. Once flashed, it should end up in the boot ROM (the RPI-RP2 drive) by its third start, with no button pressed. Then flash the real firmware. The drill build overwrites `glassdeck-scanner.uf2`, so build again without the feature first.

### If the calibration is lost

```powershell
glassdeck scanner restore-calibration --backup D:\keyboard-backups\stock --save-current D:\flash-now.bin
```

This puts the backup's whole settings partition back, so the keymap, profiles and rest references go back too. **It has never been run on a real keyboard.**

1. It only goes on if the running firmware's USB serial is the backup's.
2. It saves all 16 MiB of flash to the new file given by `--save-current`.
3. It stops if the keyboard's calibration still loads, whether or not it's the backup's.
4. It rewrites the sectors that differ, reads the whole partition back, and checks that it matches the backup.

The boot ROM can't report which keyboard it belongs to, so every command that reboots into it only uses the one on the same USB port, and stops if it isn't there. If you used a reset button, plug the keyboard back in without pressing it. If its firmware won't start at all (for example, the whole flash was erased), **unplug every other RP2040** and add `--put-firmware-back`. That saves the flash, stops if a calibration still loads, then puts the backup's firmware back and starts it to read the serial. It checks the calibration again before it writes the partition. Another RP2040 left plugged in could have its firmware overwritten.

### If something goes wrong

| Problem | What to do |
|---|---|
| `backup` fails at "claiming the boot ROM's PICOBOOT interface" | The driver isn't installed. The keyboard is in boot mode now, so do step 2 of the driver setup, replug, and back up again into a new folder. |
| `flash` reports another RP2040 in its boot ROM | Unplug the other board. If it's this keyboard, replug it so it starts its firmware. |
| `flash` reports that the calibration doesn't match | The backup is of a different keyboard. Back up this one first. |
| The new firmware crashes | After three crashes in a row it reboots into the boot ROM. Run `restore`. |
| `flash` or `restore` can't read the calibration | See [If the calibration is lost](#if-the-calibration-is-lost). |
| The new firmware misbehaves | `glassdeck scanner restore --backup <folder>` puts stock back. |

## Licences

`src/` is ported from Keyglass, under `LICENSE.keyglass`. `littlefs/` is littlefs v2.9.3, the version the stock firmware uses, under its own `LICENSE.md`.
