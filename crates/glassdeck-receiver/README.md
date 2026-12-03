# glassdeck-receiver

The keyboard's Link server: the Decoder and Compositor stages, the widget host, and the local background player. A binary. On Linux it is the keyboard program; on Windows it builds as a preview window that stands in for the keyboard.

```mermaid
flowchart LR
  link["Link, USB or TCP"] --> step[glassdeck_proto::step]
  step --> dec[Decoder] --> mb[Mailbox] --> comp[Compositor]
  step --> put[put: files] --> dir[Director]
  step --> wid[widgets] --> comp
  dir --> local[local backgrounds] --> comp
```

## What it does

- Takes one host session at a time and runs each message through glassdeck-proto's session table. With `--usb-function`, sessions only come over USB, and it opens no port. Otherwise they come over TCP, on `--listen` (`sessions`).
- USB on the keyboard (`usb_link`): the PC starts a session with a request to ep0. That first cancels what's left of the old one. The PC drops what it can of any data the USB controller still holds. `linux/aio.rs` keeps several transfers going and cancels them, which FunctionFS's blocking reads and writes can't do.
- `upstream`: queues what goes to the host, up to 4 MiB, so nothing waits for the host to read. One thread sends it, clock replies first. If it's full, the session is closed.
- Decodes `Live` frames on arrival (dropping stale ones) and `Paced` frames at their time (`playout`, `PACED_PLAYOUT_DELAY_US` behind).
- `screen`: which source owns the screen. A host stream first, then the chosen local background, then the built-in canvas. `Screen`, `Event` and `Effect` form one table, and `director::Director` carries out the effects.
- `local`: backgrounds played with no host. Video through its own decoder (`mp4` parses the MP4), canvases and images through glassdeck-gpu. A web background only plays streamed from the host.
- `put`: installs the `.board`s the host sends through `<name>.tmp` and a rename. It refuses `.deck`s. An upload must open as the board its file name says before it replaces anything.
- `widgets`: runs each placed widget's `keyboard.luau` through glassdeck-widget (its own VM) and sends its looks to the compositor as scenes for the GPU, or as pixels without one. Each widget has its own layer, later ones in the layout go on top, and they can overlap.
- `switching`: what's on screen keeps playing until the next background's first picture replaces it, and only once that picture is up does the old one stop. `indicator` draws a line along the bottom edge while an upload or a slow start takes a while.
- [Murrine](../murrine), our own GPU driver, draws the widgets, canvases and images. ARM's driver only draws in murrine-test's comparisons:
  - A canvas or image that fails stops, as when its script fails, and the screen table decides what's shown next.
  - The widgets failing ends the receiver, and the launcher starts it again. If the GPU can't open at all, the CPU draws the widgets.

  When the receiver stops with an error, the launcher adds its last messages and the kernel's to `/home/root/glassdeck/crash.log`, which `glassdeck keyboard logs` shows the end of.
- Bridge messages: each `ScriptMessage` goes to the background's renderer or a widget's VM, and `upstream` sends their `HostEvent`s back to the host.
- `overlay` and `keymap`: key labels from the keymap's base layer, in Noto Sans JP Bold (glassdeck-widget's `fonts/`, OFL).

## Platforms

| | Linux (keyboard) | Windows (preview) |
|---|---|---|
| Decoder | Rockchip MPP (`linux/mpp.rs`, `mpp_shim.c`), pictures stay in DMA buffers | Media Foundation (`windows/decode.rs`) |
| Compositor | DRM/KMS atomic commits: every background on `Cluster0`, compressed (AFBC). Decoded video is turned by the display, and canvases and images are drawn turned by Murrine. The key layer is on the primary plane above it. `Esmart0` is free | `minifb` window, blended on the CPU |
| Renderers | Separate processes over the compositor socket (`linux/renderer.rs`) | Canvases and images drawn in-process with glassdeck-gpu's library. Web backgrounds are not drawn (the host renders them with CEF instead) |
| Default `--listen` (TCP) | `0.0.0.0:7878` | `127.0.0.1:7878` |
| Data folder | `/var/lib/glassdeck/` | `C:\ProgramData\Glassdeck\` |

The Linux build needs Rockchip MPP through `pkg-config` (`rockchip_mpp`). Build for the keyboard with:

```sh
sh device/keyboard-build.sh glassdeck-receiver
```

## Options

`--listen`, `--font`, `--no-labels`, `--layout ansi|iso`, `--packages`, `--state`.

- `--packages` (default `/var/lib/glassdeck/packages/`): every installed `.board`, backgrounds and widgets.
- `--state` (default `/var/lib/glassdeck/state/`): `background` (the chosen background), `widgets.json` (the layout), `blocked.json` (packages made for an older API that crashed, so they aren't run) and `locale` (the PC's regional settings, so scripts have them at boot before the PC is back; renderers get them in `GLASSDECK_LOCALE`). Written only when they change, and restored at boot.

## Running on a board

On the Orange Pi stand-in (receiver built in `/opt/glassdeck/local`) it runs as the systemd service [`glassdeck-receiver`](../../device/systemd/glassdeck-receiver.service). The service starts at boot and restarts 2 s after any exit. Install it with `sh device/install-receiver-service.sh root@10.0.0.186`.

- Restart: `systemctl restart glassdeck-receiver`
- Stop: `systemctl stop glassdeck-receiver`
- Logs: `journalctl -u glassdeck-receiver -f`

On the real keyboard, glassdeck-bootstrap (`device/packages/glassdeck-bootstrap`) starts it at boot in place of Flux's UI, keeping the stock bridge. The root README's Getting started section installs it.

## Test

Tests in `linux/` (compositor, MPP, renderer) only run on Linux.
