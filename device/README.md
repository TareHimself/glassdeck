# The keyboard

The keyboard's hardware, how to work on it without breaking it, and what to do when something goes wrong. This folder also has the scripts that build the keyboard's programs and pack them.

## Hardware

| Part | What it is |
|---|---|
| Computer | Rockchip RK3566 with a Mali-G52 GPU |
| Memory | 2 GB |
| Storage | 8 GB |
| Screen | 1920x1080 at 60 Hz |
| Key scanner | RP2040 with 16 MiB of its own flash, reading 160 Hall-effect sensors |
| System | Buildroot 2024.02 with Linux 6.1 and glibc 2.36 |

The computer and the key scanner share one USB cable through a hub inside the keyboard, so your PC sees two devices. The key scanner also switches the computer on, so the screen is off while the key scanner waits in its boot ROM.

Two names for Flux's software come up in the code. Oates is the key scanner's firmware, and garfield is the USB bridge on the Linux side.

## Safety

The code stops the mistakes that can't be undone:

| Mistake | What stops it |
|---|---|
| Overwriting the sensors' calibration at the end of the key scanner's flash | `glassdeck scanner` refuses any write there that isn't a restore from this keyboard's backup, and the firmware never writes the calibration files |
| Flashing a `.uf2` that reaches the calibration, that isn't Glassdeck's firmware, or with no backup | `glassdeck scanner flash` refuses |
| A package that writes to partitions, memory, the GPU's settings or garfield | `build-ipk.py` won't build it ([package_guard.py](package_guard.py)) |
| Shader code that would hang the GPU | The shader compiler refuses to write it |
| Running murrine-test as root | It stops before it touches the GPU |

When you add something that could break the keyboard, add its check to the code, with a test.

The code can't stop what you do by hand:

- Never copy a `.uf2` onto the key scanner's drive yourself. That skips every check, and the calibration can't be remade. [firmware/README.md](../firmware/README.md#the-calibration-at-the-end-of-flash) explains why.
- Back up the keyboard before you change anything, and keep a copy somewhere other than your PC.
- Don't cause a GPU fault on purpose to test what happens after one.
- Start a new test program's package from [murrine-test's](packages/murrine-test/control/postinst). It runs as `nobody`, with a time limit, and draws off-screen.

## If something goes wrong

| Problem | What to do |
|---|---|
| Glassdeck doesn't come up | Restart the keyboard. After two starts in a row where Glassdeck doesn't stay up, it goes back to Flux's software by itself. |
| An update misbehaves | `glassdeck keyboard rollback` puts the last build that worked back. |
| Typing stopped and an RPI-RP2 drive appeared | The key scanner is in its boot ROM. `glassdeck scanner reboot` starts its firmware again. If it crashes again, see [Flash a keyboard](../firmware/README.md#flash-a-keyboard). |
| The key scanner doesn't start at all | Unplug the keyboard, hold its reset button while you plug it back in, then run `glassdeck scanner restore --backup <backup>`. There are two buttons on the back, and the key scanner's is the one closest to the edge. |
| The Linux side doesn't start, even with Flux's software | Flux's support says Polymath 1.4.0.7 can reinstall it from its firmware tab, as long as Polymath recognizes Oates on the key scanner. Put Oates back first with `glassdeck scanner restore`. We haven't tried this. |

Without Oates or a backup of it, that last way back is gone, so keep the backup safe.

## Build and install

[The main README](../README.md#3-put-glassdeck-on-the-keyboard) has the steps.
