# Glassdeck desktop app

The app where you make widgets, backgrounds and key effects, lay them out on a picture of the keyboard's screen, and send the result with Apply to keyboard. It also backs up and updates the keyboard.

Apply to keyboard goes through glassdeckd, which the app starts if it isn't running. Backups and updates don't need it.

`src-tauri/` is the Rust side and `src/` is the React window. Your library is in `%APPDATA%\Glassdeck\library`, one folder per package. Backups go in `%APPDATA%\Glassdeck\backups` unless you choose another folder.

## Run

You need Node 22 or later, pnpm, and glassdeckd built with `cargo build -p glassdeckd` from the repo root. The canvas preview is Rust built as WebAssembly, so every `pnpm` script below also needs the `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`) and `wasm-bindgen`, at the version `Cargo.lock` has for it (`cargo install wasm-bindgen-cli --version <that version>`). Script checks, canvas previews and the editors also need the native libraries and language servers in `target/native` (see [native/README.md](../../native/README.md)).

```sh
pnpm install
pnpm tauri dev
```

Windows can give a program started by a packaged app its own copy of `%APPDATA%`, so the app and glassdeckd exit with an error when started that way. Run them from your own terminal or the Start menu.

Closing the window hides the app in the tray, unless "When you close the window" is set to Quit Glassdeck in Settings. So a dev run keeps going until you quit it from the tray.

Under `pnpm tauri dev`, the app prints to that terminal. Started any other way, it has no console and writes to `%APPDATA%\Glassdeck\logs\app.log`.

A debug run rewrites `src/bindings.ts`, the TypeScript types and commands that tauri-specta generates. Commit it with the Rust change that caused it, because `cargo test -p glassdeck-desktop` fails while it's stale. A new command also has to be listed in `src-tauri/build.rs` and allowed in `src-tauri/capabilities/default.json`, and a test checks both.

## Test in a browser

```sh
pnpm dev:mock
```

This serves the app at `http://localhost:1421` with a fake backend from `src/mock/` in place of Tauri. It has a sample library and stands in for glassdeckd, the keyboard and the language servers, so you need none of them, or the native libraries. You still need Rust and wasm-bindgen for the canvas preview.

```sh
pnpm test:e2e
```

This builds the app in that mode and runs the Playwright tests in `e2e/` against the build, in the Edge already installed on your PC, so Playwright downloads no browser. A test can change the fake keyboard and other state through `window.glassdeckMock`. If the app calls a command that has no handler in `src/mock/backend.ts`, the call throws, so add a handler with every new command.

## Icon

`app-icon.svg` is the app's icon, which the window and the tray show. After changing it, run `pnpm tauri icon app-icon.svg -o <a temporary folder>`, then copy over only the files that are already in `src-tauri/icons`. The others are for Android, iOS, macOS and the Microsoft Store.

## Build

```sh
pnpm tauri build
```

This makes an NSIS installer under `target/release/bundle/nsis/`.
