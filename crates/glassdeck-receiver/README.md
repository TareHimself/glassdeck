# glassdeck-receiver

The keyboard's end of the Link. It takes sessions from glassdeckd on the host, decodes streams, plays the backgrounds installed on the keyboard, runs widgets and key effects, and composites them on the panel with the key labels on top. On Windows the same crate builds a preview window that stands in for the keyboard.

## On the keyboard

glassdeck-bootstrap's launcher (`device/packages/glassdeck-bootstrap`) starts the receiver at boot in place of Flux's UI and Weston, with the receiver's USB function beside Flux's own bridge. It starts the receiver like this:

```sh
glassdeck-receiver --usb-function /dev/ffs-glassdeck --panel-rotation 180 \
  --keymap /home/root/flux/config/keymap.json --scanner-uart /dev/ttyS3 \
  --packages /var/lib/glassdeck/packages/ --state /var/lib/glassdeck/state/
```

The launcher reads the rotation from Weston's config, and keeps packages and state in `/home/root/glassdeck/` instead when `/var/lib` is in memory or can't be written. When the receiver exits, the launcher starts it again 2 s later. The receiver's output goes to `/home/root/glassdeck/receiver.log`, and after an exit with an error the launcher adds its last lines and the kernel's to `crash.log` in the same folder. `glassdeck keyboard logs` prints the end of both.

To build for the keyboard and update it, run these from the repo root in Git Bash or WSL:

```sh
sh device/keyboard-build.sh --fetch-mpp root@<board>   # once, copies Rockchip MPP into target/keyboard-sysroot
sh device/update-keyboard.sh
```

`update-keyboard.sh` builds the receiver and glassdeck-gpu in Docker into `target/keyboard/`, packs `glassdeck-bootstrap.ipk` with `device/build-packages.sh`, then runs `glassdeck keyboard update`. The packing step refuses binaries built from a different commit, so if you build by hand, build both together with `sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu`.

## What to know

The receiver takes one host session at a time. With `--usb-function`, sessions only come over USB and it opens no port. Otherwise it listens for TCP on `--listen`, `0.0.0.0:7878` by default. Over USB, a new session from the host closes the old one before it starts. If more than 4 MiB of messages to the host are waiting, the host has stopped reading, and the receiver closes the session.

The host installs packages as `<id>.board` files, and the receiver refuses anything else. Each upload is written to `<name>.tmp` and only renamed into place once it opens as a package whose id matches its file name.

A stream from the host owns the screen while it runs. Otherwise the chosen background plays, and the built-in gradient shows when there's none or it has failed. What's on screen keeps playing until the next one's first picture is up, so a switch never freezes or goes black. When an upload or a new background takes longer than 0.4 s, a thin line moves along the panel's bottom edge.

Canvases, image backgrounds and key effects are drawn by glassdeck-gpu, which the receiver starts as a separate process for each. It has to be in the same folder as the receiver, and it runs as the unprivileged `glassdeck-renderer` user, which the bootstrap package creates. Video backgrounds play through the receiver's own MP4 reader and Rockchip MPP.

Widgets run inside the receiver, each placed widget's `keyboard.luau` in its own Luau VM. [Murrine](../murrine/README.md) draws them into the key layer with the labels over them. If Murrine can't open, the CPU draws the widgets instead. If drawing fails after that, the receiver exits and the launcher starts it again. Key effects go on a layer of their own, between the background and the key layer.

The state folder holds the chosen background (`background`), the key effect (`effect`), the widget layout (`widgets.json`), the blocked packages (`blocked.json`) and the PC's regional settings (`locale`), so all of them come back after a restart before the host reconnects. When a package made for an older API crashes, the receiver blocks it by its id and `.deck` digest, and sends the list of blocked packages to the host.

When the host sends its time, the receiver sets the keyboard's clock to it. The receiver also checks its own binary every 2 s and exits once a new one is installed over it, so the launcher starts the new build without a replug.

With `--scanner-uart`, the receiver reads which keys are held from the key scanner. Holding Shift relabels the keys, and presses go to the key effect and the background. Nothing typed is kept or logged.

## The Windows preview

```sh
cargo run -p glassdeck-receiver
glassdeckd run --keyboard 127.0.0.1:7878
```

The preview listens on `127.0.0.1:7878` and keeps packages and state in `C:\ProgramData\Glassdeck\`. It decodes video with Media Foundation, draws canvases and images with glassdeck-gpu's library on your PC's GPU, and blends widgets and labels on the CPU. It has no key scanner, so there are no key effects, and it leaves your PC's clock alone.

## A stand-in board

A Linux board with Rockchip MPP can stand in for the keyboard over TCP. `sh device/install-receiver-service.sh root@<board>` installs [a systemd service](../../device/systemd/glassdeck-receiver.service) that runs the receiver built in `/opt/glassdeck/local` at boot and restarts it 2 s after any exit. Connect with `glassdeckd run --keyboard <board>:7878`. As on the keyboard, canvases and images need glassdeck-gpu beside the receiver and a `glassdeck-renderer` user.

## Testing

```sh
cargo test -p glassdeck-receiver
```

The tests in `src/linux` cover the display, MPP, renderers and USB I/O. They only build on Linux with Rockchip MPP found through `pkg-config`, so Windows and CI skip them.

`usb_link.rs` and `linux/aio.rs` follow the struct layouts in Linux's FunctionFS, USB and AIO headers, under GPL-2.0 WITH Linux-syscall-note.
