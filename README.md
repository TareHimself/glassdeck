# Glassdeck

The Flux keyboard has a 1920x1080 screen under its keys. Glassdeck is new software for that screen. You lay out what it shows in an app on your PC, then press Apply to keyboard to put it there.

![The Glassdeck app's Overview with the Aurora canvas, five widgets and the Ripple key effect](docs/pictures/app-overview.webp)

Glassdeck is pre-release, so the app, glassdeckd and the keyboard's programs need to come from the same version of the repo.

## What goes on the screen

A background fills the screen behind the keys. It can be a video, a picture, or a canvas, which is a Slang shader the keyboard's GPU draws live. You can also stream one of your monitors to the screen instead.

![The canvas editor with the Aurora sample's Slang source and its live preview](docs/pictures/canvas-editor.webp)

Widgets sit in boxes you place, usually in the band above the function keys. A widget is a Luau script that draws on the keyboard. When it needs something from your PC, like the CPU load or the weather, it has a second script, `host.luau`, that runs on your PC and sends it over.

![The widget editor with the Weather sample's keyboard.luau, its preview and its Place option](docs/pictures/widget-editor.webp)

A key effect plays under the key labels each time you press a key.

![The effect editor with the Ripple sample, mid-ripple after pressing H, J and K in its preview](docs/pictures/effect-editor.webp)

You make all of these in the app, which previews your changes as you type. Nothing reaches the keyboard until you press Apply to keyboard.

The [docs site](https://tarehimself.github.io/glassdeck/) explains how to write your own, and `content/` has the samples in these pictures.

## How it fits together

```mermaid
flowchart LR
  subgraph host [your PC, Windows]
    app[desktop app] -- local HTTP API --> d[glassdeckd]
    cli[glassdeck CLI] -- local HTTP API --> d
  end
  subgraph keyboard [keyboard, Linux]
    r[glassdeck-receiver]
    gpu[glassdeck-gpu] --> r
  end
  d -- Link, over USB --> r
```

On your PC, glassdeckd runs in the background. It keeps the USB connection to the keyboard, remembers the theme you last applied, runs each package's `host.luau`, and streams monitors. The desktop app keeps your library and themes, and sends a theme to glassdeckd when you press Apply to keyboard. The `glassdeck` CLI talks to glassdeckd as well.

On the keyboard, glassdeck-receiver shows streams and video backgrounds, runs the widgets, and puts everything on the display. glassdeck-gpu draws canvas and picture backgrounds and key effects. Both draw through Murrine, our own driver for the keyboard's Mali-G52 GPU.

## Getting started

### What you need

| Tool | For |
|---|---|
| Windows, Rust (stable) | everything on your PC |
| `uv` (Python 3.13+) | silo, which builds the native libraries and CEF. uv fetches the silo that `native/pyproject.toml` pins |
| Node 22+ and pnpm | the desktop app |
| Docker | building the keyboard's programs |
| Rockchip MPP headers, copied once over SSH from a board that has MPP (an Orange Pi 3B works, the keyboard itself has no SSH) | building the receiver |

### 1. Build the PC side

```sh
cd native && uv run python build.py && cd ..   # Slang, the Luau checker and the editors' language servers, into target/native
cargo build
```

`cargo build` also builds glassdeck-cef, which downloads and builds CEF the first time. Nothing uses it, so you can leave it out with `cargo build --workspace --exclude glassdeck-cef`, and the same for `cargo test`.

### 2. Run glassdeckd and the app

Start glassdeckd in one terminal, from the repo root.

```sh
cargo run -p glassdeckd -- run
```

It talks to the keyboard over USB. To use a stand-in board on the network instead, pass `--keyboard <ip>:7878`. Leave out `--log` while you set up, because with it the output goes to `%APPDATA%\Glassdeck\glassdeckd\logs\glassdeckd.log` and the console closes.

Then start the app in another terminal.

```sh
cd apps/desktop
pnpm install
pnpm tauri dev
```

With no keyboard or glassdeckd at all, `pnpm dev:mock` serves the app with a fake backend at `http://localhost:1421`.

Start both from your own terminal. Windows can give programs started by a packaged app their own copy of `%APPDATA%`, so Glassdeck refuses to start from one.

### 3. Put Glassdeck on the keyboard

Builds for the keyboard run in Docker against the stock keyboard's glibc 2.36. From the repo root, in Git Bash or WSL, build the keyboard's programs and every `.ipk` into `target/packages`:

```sh
sh device/keyboard-build.sh --fetch-mpp root@<board>    # once, copies Rockchip MPP into target/keyboard-sysroot
sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu
sh device/build-packages.sh
```

Back up the keyboard from the app's Keyboard page before you change anything. It uses `glassdeck-backup.ipk` from `target/packages`, and walks you through the driver the key scanner needs. Then install:

```sh
cargo run -p glassdeck -- keyboard install target/packages/glassdeck-bootstrap.ipk
```

Restart the keyboard. The install takes effect at the next boot, and the keyboard goes back to Flux's own software by itself after two boots where Glassdeck doesn't come up. `cargo run -p glassdeck -- keyboard logs` shows the install, launcher and receiver logs. The app's Install Glassdeck button isn't ready yet, so install with the CLI.

After that, `sh device/update-keyboard.sh` builds Glassdeck and updates the keyboard. It waits until the new build has been up for a minute, and prints whether the keyboard needs a restart too. If the update doesn't work, `cargo run -p glassdeck -- keyboard rollback` goes back to the last build that did. The first update from a build without an ID needs `--no-rollback`, so keep its `.ipk` and go back with `keyboard install`.

## Tests

```sh
cargo test --workspace --exclude glassdeck-cef
```

Some tests are ignored by default because they need a GPU or `ffmpeg` on `PATH`. Run them with:

```sh
cargo test --workspace --exclude glassdeck-cef -- --ignored
```

The app's own tests are in [apps/desktop](apps/desktop/README.md).

## Layout

| Path | Contents |
|---|---|
| `crates/` | Rust crates, one workspace. Most have their own README |
| `apps/desktop/` | The desktop app. `src-tauri/` is in the workspace, `src/` is its React frontend |
| `apps/docs/` | The docs site |
| `native/` | C++ wrappers over Slang and Luau's Analysis library, the shader compiler, and their silo recipes |
| `device/` | Keyboard build scripts and `.ipk` packaging |
| `firmware/` | The key scanner's firmware, its own Cargo workspace |
| `notices/` | Each build's third-party notices, and the check that keeps their licences to an accepted list |
| `content/` | Sample widgets, canvases and key effects, and a theme that uses them |

## License

Glassdeck is under the [MIT License](LICENSE). Code and files from other projects keep their own licenses:

| From | License |
|---|---|
| Keyglass: the key layout and the key scanner's code | `LICENSE.keyglass` in [glassdeck-layout](crates/glassdeck-layout/LICENSE.keyglass), [glassdeck-scanner-proto](crates/glassdeck-scanner-proto/LICENSE.keyglass), [glassdeck-scanner-dsp](crates/glassdeck-scanner-dsp/LICENSE.keyglass), [glassdeck-scanner-usb](crates/glassdeck-scanner-usb/LICENSE.keyglass) and [firmware](firmware/LICENSE.keyglass) |
| Mesa: parts of Murrine and its shader compiler | `LICENSE.mesa` in [murrine](crates/murrine/LICENSE.mesa) and [glassdeck-shaderc](native/glassdeck-shaderc/LICENSE.mesa), and [v7.xml's license](crates/murrine/genxml/mesa-26.3.1/LICENSE) |
| Arm's libGPUCounters: Murrine's counter table | [LICENSE.libgpucounters](crates/murrine/LICENSE.libgpucounters) |
| Linux and Arm kernel headers: definitions in Murrine and the receiver | In the comments beside them |
| PCG3D: the canvases' random values | [LICENSE.pcg3d](crates/glassdeck-slang/slang/LICENSE.pcg3d) |
| littlefs: the key scanner's file system | [LICENSE.md](firmware/littlefs/LICENSE.md) |
| Noto Sans JP: the widgets' built-in font | [OFL.txt](crates/glassdeck-widget/fonts/OFL.txt) |

Libraries downloaded by the builds have their own licenses too. [notices](notices/README.md) lists them for each build.
