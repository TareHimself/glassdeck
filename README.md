# Glassdeck

A customization stack for the Flux keyboard's 1920x1080 display. The display is driven by an RK3566 board (Mali-G52, GLES 3). Glassdeck streams video to it from a Windows host, plays backgrounds on the keyboard itself, and runs widgets on the band above the F-row.

Pre-release. Package formats and the protocol are versioned, and a build refuses versions other than its own.

## Vocabulary

| Term | Meaning |
|---|---|
| Pipeline | Source -> Encoder -> Link -> Decoder -> Compositor |
| host | The Windows PC that runs glassdeckd and streams to the keyboard |
| keyboard | The RK3566 board, running Linux |
| stream | A named feed, such as `monitor-q27g4zd` |
| package | A `.deck` to share, or the `.board` made from it for the keyboard: a background (video, web, canvas or image) or a widget. Its id is `{tld}.{entity}.{name}`, such as `local.user.clock`, unique within its type; Glassdeck keys it by its qualified id, `{type}.{id}`, such as `widget.local.user.clock` |
| canvas | A Slang `[Canvas]` shader, with optional passes into render targets (feedback included), plus optional `keyboard.luau`, `options.luau`, `host.luau` and `bridge.luau`, packed as a background `.deck` with its source. Only its `.board` has compiled code |
| widget | A widget package with a keyboard half and an optional host half |
| bridge | The messages between a package's two halves, declared in `bridge.luau`: `bridge.on.<msg>` hears one, `host.bridge.<msg>` or `keyboard.bridge.<msg>` sends one |
| theme | The background, an optional stream, and the placed widgets, each with its options. The desktop app owns themes and pushes the active one |
| options | What `options.luau` declares and the user chooses |

## Processes

```mermaid
flowchart LR
  subgraph host [host, Windows]
    app[desktop app] -- local HTTP API, WHEP --> d[glassdeckd]
    cli[glassdeck CLI] -- local HTTP API --> d
    w[source workers<br/>glassdeckd source] -- localhost socket --> d
  end
  subgraph keyboard [keyboard, Linux]
    r[glassdeck-receiver]
    gpu[glassdeck-gpu] -- compositor socket --> r
    web[glassdeck-local-web] -- compositor socket --> r
  end
  d -- Link, over USB --> r
```

- Source and Encoder run in a source worker (one process per source, because CEF starts once per process).
- glassdeckd owns the Link, keeps the active theme, runs the host halves of its background and widgets, and serves stream previews to the app (WHEP). The app owns the library, themes and options; glassdeckd only bridges.
- glassdeck-receiver decodes (Rockchip MPP) and composites (DRM/KMS planes). With nothing streaming it starts a renderer process for the chosen background.

## Getting started

### What you need

| Tool | For |
|---|---|
| Windows, Rust (stable) | everything on the host |
| `uv` (Python 3.13+) | silo, which builds CEF during `cargo build` and the native libraries. uv fetches the silo that `native/pyproject.toml` pins |
| Node 22+ and pnpm | the desktop app |
| Docker | building the keyboard's programs |
| Rockchip MPP headers, copied once over SSH from a board that has MPP (an Orange Pi 3B works; the keyboard itself has no SSH) | building the receiver |

### 1. Build the host side

```sh
cd native && uv run python build.py && cd ..   # Slang, the Luau checker and the editors' language servers, into target/native
cargo build
```

### 2. Run glassdeckd and the app

In one terminal, from the repo root:

```sh
cargo run -p glassdeckd -- run
```

It talks to the keyboard over USB. To use a stand-in board on the network, pass `--keyboard <ip>:7878`. Leave out `--log` while setting up: with it, output goes to `%LOCALAPPDATA%\Glassdeck\logs\glassdeckd.log` and the console closes.

In another:

```sh
cd apps/desktop
pnpm install
pnpm tauri dev
```

With no keyboard or glassdeckd at all, `pnpm dev:mock` serves the frontend with a fake backend at `http://localhost:1421`.

Run both from your own terminal. An app that sandboxes the programs it starts (the Claude desktop app is one) redirects their `%APPDATA%` writes into its own storage, so the library you make there doesn't show up anywhere else.

### 3. Put Glassdeck on the keyboard

Build the keyboard's programs and every `.ipk` into `target/packages`:

```sh
sh device/keyboard-build.sh --fetch-mpp root@<board>    # once
sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu
sh device/build-packages.sh
```

Back up the keyboard from the app's Keyboard page before changing anything. It uses `glassdeck-backup.ipk` from `target/packages`, and walks through the driver the key scanner needs. Then install:

```sh
cargo run -p glassdeck -- keyboard install target/packages/glassdeck-bootstrap.ipk
```

Restart the keyboard: the install takes effect at the next boot, and the keyboard goes back to Flux's software by itself after two boots where Glassdeck doesn't come up. `cargo run -p glassdeck -- keyboard logs` shows the install, launcher and receiver logs. The app's Install Glassdeck button isn't ready yet, so install with the CLI.

To build and update Glassdeck later:

```sh
sh device/update-keyboard.sh
```

It waits until the new build has been up for a minute, and says if the keyboard needs a restart too. If the update doesn't work, `cargo run -p glassdeck -- keyboard rollback` goes back to the last build that did. The first update from a build without an ID needs `--no-rollback`, so keep its `.ipk` and go back with `keyboard install`.

## Build

### Host (Windows)

```sh
cargo build
```

glassdeck-capture's build script builds CEF with silo; see [its README](crates/glassdeck-capture/README.md).

### Native libraries

Slang, the Luau checker and the editors' language servers (luau-lsp, slangd) are loaded at run time from `target/native`. Build them once with silo:

```sh
cd native
uv run python build.py
```

See [native/README.md](native/README.md) for where each program looks.

### Desktop app

See [apps/desktop/README.md](apps/desktop/README.md).

### Keyboard (aarch64 Linux)

Builds run in Docker against the stock keyboard's glibc 2.36. From the repo root (Git Bash or WSL):

```sh
sh device/keyboard-build.sh --fetch-mpp root@<board>   # once: copies Rockchip MPP into target/keyboard-sysroot
sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu
```

Binaries land in `target/keyboard/`. glassdeck-local-web is C and builds on the board with meson; see [device/glassdeck-local-web/README.md](device/glassdeck-local-web/README.md).

## Test

```sh
cargo test --workspace
```

Some tests are `#[ignore]` because they need a GPU or `ffmpeg` on `PATH`. Run them with:

```sh
cargo test --workspace -- --ignored
```

## Layout

| Path | Contents |
|---|---|
| `crates/` | Rust crates, one workspace. Most have their own README |
| `apps/desktop/` | The desktop app: `src-tauri/` is in the workspace, `src/` is its React frontend |
| `native/` | C++ wrappers over Slang and Luau's Analysis library, and their silo recipes |
| `device/` | Keyboard build scripts, `.ipk` packaging, and glassdeck-local-web |
| `firmware/` | The key scanner's firmware, its own Cargo workspace |
| `canvases/` | Canvas sources, each with a `manifest.json`. `gradient` is the built-in canvas |
| `modules/` | Example widget sources, each with a `manifest.json` |

## License

Glassdeck is under the [MIT License](LICENSE). Code and files from other projects keep their own licenses:

| From | License |
|---|---|
| Keyglass: the key layout and the key scanner's code | `LICENSE.keyglass` in [glassdeck-layout](crates/glassdeck-layout/LICENSE.keyglass), [glassdeck-scanner-proto](crates/glassdeck-scanner-proto/LICENSE.keyglass), [glassdeck-scanner-dsp](crates/glassdeck-scanner-dsp/LICENSE.keyglass) and [firmware](firmware/LICENSE.keyglass) |
| Mesa: parts of Murrine and its shader compiler | `LICENSE.mesa` in [murrine](crates/murrine/LICENSE.mesa) and [glassdeck-shaderc](native/glassdeck-shaderc/LICENSE.mesa), and [v7.xml's license](crates/murrine/genxml/mesa-26.3.1/LICENSE) |
| Arm's libGPUCounters: Murrine's counter table | [LICENSE.libgpucounters](crates/murrine/LICENSE.libgpucounters) |
| Linux and Arm kernel headers: definitions in Murrine and the receiver | In the comments beside them |
| PCG3D: the canvases' random values | [LICENSE.pcg3d](crates/glassdeck-slang/slang/LICENSE.pcg3d) |
| littlefs: the key scanner's file system | [LICENSE.md](firmware/littlefs/LICENSE.md) |
| Noto Sans JP: the widgets' built-in font | [OFL.txt](crates/glassdeck-widget/fonts/OFL.txt) |

Libraries downloaded by the builds have their own licenses too.
