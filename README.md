# Glassdeck

[![CI](https://github.com/TareHimself/glassdeck/actions/workflows/ci.yml/badge.svg)](https://github.com/TareHimself/glassdeck/actions/workflows/ci.yml)
[![Docs](https://github.com/TareHimself/glassdeck/actions/workflows/docs.yml/badge.svg)](https://tarehimself.github.io/glassdeck/)

Software for the 1920x1080 screen under the Flux keyboard's keys. You design what the screen shows in an app on your PC, and Apply to keyboard puts it on the keyboard.

![The Glassdeck app's Overview with the Aurora canvas, five widgets and the Ripple key effect](docs/pictures/app-overview.webp)

## Highlights

- Backgrounds from a video, a picture, a live view of one of your monitors, or a Slang shader that the keyboard's GPU draws.
- Widgets written in Luau that you place anywhere on the screen. A widget can run a second script on your PC to send it things like the CPU load or the weather.
- Key effects that play under the key labels as you type.
- An editor for each, with a preview that updates as you type. The keyboard only changes when you press Apply to keyboard.
- Keyboard backups and updates, with a way back to the last build that worked.

## Overview

Glassdeck takes over the keyboard's screen from Flux's own software. A program on your PC sends the keyboard what to show, and the keyboard draws it with Murrine, our own driver for its Mali-G52 GPU.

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

glassdeckd runs in the background on your PC. It holds the USB connection to the keyboard, keeps the last theme you applied, runs each package's `host.luau` and streams your monitors. The app keeps your library and themes, and sends a theme to glassdeckd when you press Apply to keyboard. The `glassdeck` CLI goes through glassdeckd too.

On the keyboard, glassdeck-receiver plays streams and video backgrounds, runs the widgets and puts the final picture on the display. glassdeck-gpu draws canvases, picture backgrounds and key effects.

### Author

Glassdeck is made by [TareHimself](https://github.com/TareHimself). The key layout and the key scanner's firmware come from Keyglass.

## Usage

The background fills the screen behind the keys. It can be a video, a picture, one of your monitors streamed live, or a canvas, which is a Slang shader the keyboard's GPU draws.

![The canvas editor with the Aurora sample's Slang source and its live preview](docs/pictures/canvas-editor.webp)

Widgets are Luau scripts that draw in boxes you place, usually in the strip above the function keys. A widget that needs something from your PC comes with a second script, `host.luau`, which runs on the PC and sends it over.

![The widget editor with the Weather sample's keyboard.luau, its preview and its Place option](docs/pictures/widget-editor.webp)

A key effect plays under the key labels when you press a key.

![The effect editor with the Ripple sample, mid-ripple after pressing H, J and K in its preview](docs/pictures/effect-editor.webp)

The [docs site](https://tarehimself.github.io/glassdeck/) shows how to write your own, and the samples in these pictures are in `content/`.

## Installation

There's no release yet. Every pull request and every push to `main` builds Glassdeck, and each run of the [builds workflow](https://github.com/TareHimself/glassdeck/actions/workflows/builds.yml) keeps its downloads for 7 days. You need a Windows PC, a Flux keyboard and a GitHub account.

1. Open the newest run on `main` and download the file ending in `-setup.exe`.
2. Run it. It installs the app, glassdeckd, the `glassdeck` CLI and the keyboard build from the same commit, for your Windows account only, so it doesn't ask for admin rights. The installer isn't signed yet, so Windows may warn you about it.
3. Open Glassdeck from the Start menu. The app starts glassdeckd for you.
4. Before you change anything, back up the keyboard from the app's Keyboard page. The page takes you through installing the driver the key scanner needs.
5. The app's Install Glassdeck button doesn't work yet, so install from PowerShell, then restart the keyboard.

   ```powershell
   cd "$env:LOCALAPPDATA\Glassdeck"
   .\glassdeck.exe keyboard install packages\glassdeck-bootstrap.ipk
   ```

To update, run a newer installer. It closes Glassdeck first. Uninstalling Glassdeck from Windows Settings leaves your library and keyboard backups in `%APPDATA%\Glassdeck`.

If you'd rather not install it, the same run has the same files as a zip, `glassdeck-desktop`.

To build Glassdeck yourself, see [Development](#development).

## Feedback

Report bugs and ideas in [GitHub issues](https://github.com/TareHimself/glassdeck/issues).

## Development

### What you need

- Windows and stable Rust
- Node 22+ and pnpm, for the app
- `uv` with Python 3.13+, to build the native libraries and CEF. uv fetches the silo version that `native/pyproject.toml` pins.
- Docker, to build the keyboard's programs

### 1. Build the PC side

```sh
cd native && uv run python build.py && cd ..   # Slang, the Luau checker and the editors' language servers, into target/native
cargo build
```

### 2. Run the app

```sh
cd apps/desktop
pnpm install
pnpm tauri dev
```

If glassdeckd isn't running, the app starts the one `cargo build` put in `target/debug`. That glassdeckd connects to the keyboard over USB, writes its output to `%APPDATA%\Glassdeck\logs\glassdeckd.log`, and keeps running after you close the app. To watch its output, start it yourself from the repo root before the app.

```sh
cargo run -p glassdeckd -- run
```

To use a stand-in board on your network instead of USB, add `--keyboard <ip>:7878`.

To try the app with no keyboard or glassdeckd, run `pnpm dev:mock` instead. It serves the app with a fake backend at `http://localhost:1421`.

Run the app from a normal terminal. On Windows, programs started by a packaged app get their own copy of `%APPDATA%`, so Glassdeck won't start from one.

### 3. Put Glassdeck on the keyboard

Read [Safety](device/README.md#safety) first. Some mistakes on the keyboard can't be undone.

The keyboard's programs build in Docker against the stock keyboard's glibc 2.36. Run these from the repo root in Git Bash or WSL. They build the keyboard's programs and every `.ipk` into `target/packages`.

```sh
sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu
sh device/build-packages.sh
```

Before you change anything, back up the keyboard from the app's Keyboard page. The backup uses `glassdeck-backup.ipk` from `target/packages`, and the page takes you through installing the driver the key scanner needs. The app's Install Glassdeck button doesn't work yet, so install with the CLI.

```sh
cargo run -p glassdeck -- keyboard install target/packages/glassdeck-bootstrap.ipk
```

Restart the keyboard to start Glassdeck. If Glassdeck doesn't come up on two boots in a row, the keyboard goes back to Flux's own software by itself. `cargo run -p glassdeck -- keyboard logs` shows the install, launcher and receiver logs.

From then on, `sh device/update-keyboard.sh` builds Glassdeck and updates the keyboard. It waits until the new build has been up for a minute, then prints whether the keyboard needs a restart as well. If an update goes wrong, `cargo run -p glassdeck -- keyboard rollback` goes back to the last build that worked. Updating from a build that has no ID needs `--no-rollback`, so keep that build's `.ipk` to go back to it with `keyboard install`.

### Tests and checks

```sh
cargo test --workspace
bash scripts/check.sh lint   # also types, unused, build and test, as on every pull request
```

The checks need Python 3.12 or newer, `cargo install cargo-machete --version 0.10.1 --locked`, and `rustup target add aarch64-unknown-linux-gnu` for the keyboard's Linux code.

Tests that need a GPU or `ffmpeg` on `PATH` are ignored by default. Add `-- --ignored` to run them. The app has its own tests, described in [apps/desktop](apps/desktop/README.md).

### Layout

| Path | Contents |
|---|---|
| `crates/` | Rust crates, one workspace. Most have their own README |
| `apps/desktop/` | The desktop app. `src-tauri/` is in the workspace, `src/` is its React frontend |
| `apps/docs/` | The docs site |
| `native/` | C++ wrappers over Slang and Luau's Analysis library, the shader compiler, and their silo recipes |
| `device/` | The keyboard's hardware and safety rules, its build scripts and `.ipk` packaging |
| `firmware/` | The key scanner's firmware, its own Cargo workspace |
| `notices/` | Each build's third-party notices, and the check that keeps their licences to an accepted list |
| `builds/` | Puts each CI build's files together for download, and makes the Windows installer |
| `scripts/` | The checks to run before a pull request, which GitHub runs too |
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
| NSIS and Tauri's plugin for it: the Windows installer | [LICENSE.nsis](apps/desktop/src-tauri/windows/LICENSE.nsis) and [LICENSE.nsis-tauri-utils](apps/desktop/src-tauri/windows/LICENSE.nsis-tauri-utils) |
| Noto Sans JP: the widgets' built-in font | [OFL.txt](crates/glassdeck-widget/fonts/OFL.txt) |

Libraries downloaded by the builds have their own licenses too. [notices](notices/README.md) lists them for each build.
