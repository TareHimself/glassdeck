# glassdeck-receiver

The keyboard's Link server: the Decoder and Compositor stages, the widget host, and the local background player. A binary. On Linux it is the keyboard program; on Windows it builds as a preview window that stands in for the keyboard.

```mermaid
flowchart LR
  link[Link, TCP 7878] --> step[glassdeck_proto::step]
  step --> dec[Decoder] --> mb[Mailbox] --> comp[Compositor]
  step --> put[put: files] --> dir[Director]
  step --> wid[widgets] --> comp
  dir --> local[local backgrounds] --> comp
```

## What it does

- Accepts one host at a time on `--listen` and runs each message through glassdeck-proto's session table.
- Decodes `Live` frames on arrival (dropping stale ones) and `Paced` frames at their time (`playout`, `PACED_PLAYOUT_DELAY_US` behind).
- `screen`: which source owns the screen. A host stream first, then the chosen local background, then the built-in canvas. `Screen`, `Event` and `Effect` form one table, and `director::Director` carries out the effects.
- `local`: backgrounds played with no host. Video through its own decoder (`mp4` parses the MP4), web through glassdeck-local-web, canvases and images through glassdeck-gpu.
- `put`: installs the `.deck` packages the host sends through `<name>.tmp` and a rename. An upload must open as the package its file name says before it replaces anything.
- `widgets`: runs each placed widget's `keyboard.luau` through glassdeck-widget (its own VM) and sends its looks to the compositor as scenes for the GPU, or as pixels without one. Each widget has its own layer, later ones in the layout go on top, and they can overlap. Install progress takes them all down while it shows. On the keyboard, `--widget-driver mali` draws them with our own GPU driver instead of ARM's, which takes over for good if ours can't start or fails. The `glassdeck-try-mali` package tries ours once, for widgets, and for canvases and images, which ARM's otherwise draws: it makes `/run/glassdeck-try-mali` and restarts the receiver, which deletes that before it uses our driver. So the next start, whatever caused it, goes back to the usual driver. If a canvas's or image's process stops by itself during a trial, which a crash causes, the receiver starts it again with ARM's driver. It then uses ARM's for every canvas and image, the built-in canvas too, until it next starts; widgets don't change. If one stops with ARM's driver, the usual fallback applies, so this can't loop. Ours has drawn canvases on the live display, but not images, and this restart hasn't run there. With `--widget-driver mali`, 3 crashes of the same build switch to ARM's driver, and it stays, even after a reboot, until a receiver is installed. Only stopping and starting again in the same boot is a crash (`/run/glassdeck-mali-running` names the build), so unplugging the keyboard isn't one. Crashes are kept in the state folder's `mali-crashes.json`, and an hour without one clears them. If they can't be read or saved, ARM's driver is used. Ours has drawn the live widgets in a 40-minute trial, with canvas, video and image backgrounds and no errors. Longer runs, failing once it has started, and the crash protection on the keyboard are untested. Takes the layout from `SetWidgets` and picks up package changes while running. On each connect the receiver tells the host what it holds (`Inventory`), and deletes what `RemovePackages` names.
- Bridge messages: each `ScriptMessage` goes to the background's renderer or a widget's VM, and `upstream` sends their `HostEvent`s back to the host over the same connection.
- `overlay` and `keymap`: key labels from the keymap's base layer, in Noto Sans JP Bold (glassdeck-widget's `fonts/`, OFL).

## Platforms

| | Linux (keyboard) | Windows (preview) |
|---|---|---|
| Decoder | Rockchip MPP (`linux/mpp.rs`, `mpp_shim.c`), pictures stay in DMA buffers | Media Foundation (`windows/decode.rs`) |
| Compositor | DRM/KMS atomic commits: video plane (NV12) under the key layer on the primary plane | `minifb` window, blended on the CPU |
| Renderers | Separate processes over the compositor socket (`linux/renderer.rs`) | Canvases and images drawn in-process with glassdeck-gpu's library. Web backgrounds are not drawn (the host renders them with CEF instead) |
| Default listen | `0.0.0.0:7878` | `127.0.0.1:7878` |
| Data folder | `/var/lib/glassdeck/` | `C:\ProgramData\Glassdeck\` |

The Linux build needs Rockchip MPP through `pkg-config` (`rockchip_mpp`). Build for the keyboard with:

```sh
sh device/keyboard-build.sh glassdeck-receiver
```

## Options

`--listen`, `--font`, `--no-labels`, `--layout ansi|iso`, `--packages`, `--state`.

- `--packages` (default `/var/lib/glassdeck/packages/`): every installed `.deck`, backgrounds and widgets.
- `--state` (default `/var/lib/glassdeck/state/`): `background` (the chosen background) and `widgets.json` (the layout). Written only when they change, and restored at boot.

## Running on a board

On the Orange Pi stand-in (receiver built in `/opt/glassdeck/local`) it runs as the systemd service [`glassdeck-receiver`](../../device/systemd/glassdeck-receiver.service). The service starts at boot and restarts 2 s after any exit. Install it with `sh device/install-receiver-service.sh root@10.0.0.186`.

- Restart: `systemctl restart glassdeck-receiver`
- Stop: `systemctl stop glassdeck-receiver`
- Logs: `journalctl -u glassdeck-receiver -f`

On the real keyboard, glassdeck-bootstrap (`device/packages/glassdeck-bootstrap`) starts it at boot in place of Flux's UI, keeping the stock bridge. The root README's Getting started section installs it.

## Test

Tests in `linux/` (compositor, MPP, scanout) only run on Linux.
