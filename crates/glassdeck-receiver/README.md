# glassdeck-receiver

The main Glassdeck program on the keyboard. It gets themes and streams from glassdeckd on your PC, runs the widgets and key effects, and puts the final picture on the screen with the key labels on top. On Windows it builds as a preview window that stands in for the keyboard.

It reads which keys are held from the key scanner, for key labels and key effects. Nothing typed is kept or logged.

## On the keyboard

glassdeck-bootstrap's launcher (`device/packages/glassdeck-bootstrap`) starts the receiver at boot in place of Flux's UI, and starts it again whenever it exits. The receiver's output goes to `/home/root/glassdeck/receiver.log`, and after a crash the launcher copies the receiver's last log lines and the kernel's into `crash.log` beside it. `glassdeck keyboard logs` prints the end of both.

Run these from the repo root in Git Bash or WSL to build for the keyboard and update it.

```sh
sh device/keyboard-build.sh --fetch-mpp root@<board>   # once, copies Rockchip MPP into target/keyboard-sysroot
sh device/update-keyboard.sh
```

`update-keyboard.sh` builds the receiver and glassdeck-gpu in Docker, packs `glassdeck-bootstrap.ipk` and runs `glassdeck keyboard update`. Packing stops with an error if the two were built from different commits, so if you build by hand, build both together with `sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu`.

## The Windows preview

Start the preview, then point glassdeckd at it.

```sh
cargo run -p glassdeck-receiver
glassdeckd run --keyboard 127.0.0.1:7878
```

The preview keeps its packages and state in `C:\ProgramData\Glassdeck\`. It has no key scanner, so there are no key effects, and it leaves your PC's clock alone.

## A stand-in board

A Linux board with Rockchip MPP can stand in for the keyboard over TCP. `sh device/install-receiver-service.sh root@<board>` installs [a systemd service](../../device/systemd/glassdeck-receiver.service) that runs the receiver at boot. Connect with `glassdeckd run --keyboard <board>:7878`.

## Testing

```sh
cargo test -p glassdeck-receiver
```

The tests in `src/linux` only build on Linux with Rockchip MPP found through `pkg-config`, so Windows and CI skip them.

`usb_link.rs` and `linux/aio.rs` follow the struct layouts in Linux's FunctionFS, USB and AIO headers, under GPL-2.0 WITH Linux-syscall-note.
