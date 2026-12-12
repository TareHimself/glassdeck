# Glassdeck desktop app

The Tauri app where you edit widgets, backgrounds and key effects, place them on the keyboard, and press Apply to keyboard. The app keeps the library, the theme and every package's options. glassdeckd holds the Link to the keyboard, so Apply to keyboard goes through glassdeckd's local API, at the address the app reads from `api.json`. For setup, backups and keyboard updates, the app connects to the keyboard over USB itself, through glassdeck-setup, the same code the CLI uses.

`src-tauri/` is the Rust side (the `glassdeck-desktop` crate) and `src/` is the React and TypeScript window. The app keeps its files under `%APPDATA%\Glassdeck`, with the library in `library\`, one folder per package. Keyboard backups go in `backups\` there, unless you pick another folder.

## Run

You need Node 22 or later, pnpm, and a running glassdeckd (`cargo run -p glassdeckd -- run` from the repo root). Checks, canvas previews and the editors also need the native libraries and language servers in `target/native` (see [native/README.md](../../native/README.md)).

```sh
pnpm install
pnpm tauri dev
```

Windows can give a program started by a packaged app its own copy of `%APPDATA%`, so the app and glassdeckd exit with an error when started that way. Run them from your own terminal or the Start menu.

Closing the window hides the app in the tray, unless "When you close the window" is set to Quit Glassdeck in Settings. So a dev run keeps going until you quit it from the tray.

A debug run rewrites `src/bindings.ts`, the TypeScript types and commands that tauri-specta generates. Commit it with the Rust change that caused it, because `cargo test -p glassdeck-desktop` fails while it's stale. A new command also has to be listed in `src-tauri/build.rs` and allowed in `src-tauri/capabilities/default.json`, and a test checks both.

## Test in a browser

```sh
pnpm dev:mock
```

This serves the window at `http://localhost:1421` with an in-memory backend from `src/mock/` in place of Tauri. It has a sample library, a fake glassdeckd and keyboard, generated preview frames and a small fake language server, so you don't need glassdeckd, a keyboard or the native libraries.

```sh
pnpm test:e2e
```

This runs the Playwright tests in `e2e/` against that mode, in the Edge already installed on your PC, so Playwright downloads no browser. A test can change the fake keyboard and other state through `window.glassdeckMock`. If the window calls a command that has no handler in `src/mock/backend.ts`, the call throws, so add a handler with every new command.

## Icon

`app-icon.svg` is the app's icon, which the window and the tray show. After changing it, run `pnpm tauri icon app-icon.svg -o <a temporary folder>`, then copy over only the files that are already in `src-tauri/icons`. The others are for Android, iOS, macOS and the Microsoft Store.

## Build

```sh
pnpm tauri build
```

This makes an NSIS installer under `target/release/bundle/nsis/`.
