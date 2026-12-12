# glassdeck

The `glassdeck` command line program, for developers. It only runs on Windows. The theme, status and stream commands go through [glassdeckd](../glassdeckd), so it has to be running for those. The rest pack packages on your PC or work on the keyboard over USB, without glassdeckd.

From the repo, run it with `cargo run -p glassdeck -- <command>`, and add `--help` to any command for its options. Start it from your own terminal. Windows can redirect `%APPDATA%` to a private copy for programs that a packaged (MSIX) app starts, and the CLI reads glassdeckd's `api.json` from `%APPDATA%`, so it stops with an error when a packaged app started it.

## The active theme

Each of these changes the active theme and sends the whole theme to glassdeckd.

```sh
glassdeck bg gradient
glassdeck bg my-background.deck
glassdeck bg stream:monitor-q27g4zd
glassdeck effect none
glassdeck options --widget 0 look.tint "#ff8000"
glassdeck theme my-theme.json --library my-library
```

`bg` and `effect` take a package glassdeckd already holds, or a `.deck` file, which the CLI builds and sends with the theme. `stream:<name>` sets the stream, which covers the background whenever it's available, and `stream:none` removes it. Setting one leaves the other alone.

`options` checks a value against the package's `options.luau` before sending anything, as the app does. `glassdeck status` prints the Link, the stream, the background and any blocked packages.

## Packing and recording

```sh
glassdeck pack content/widgets/cpu-meter
glassdeck pack my-canvas --watch
glassdeck board my-widget.deck --out my-widget.board
glassdeck convert clip.mp4
```

`pack` checks the package's scripts and shader, then writes `<folder>.deck`. `--watch` only works on canvas folders, and packs again whenever a file in the folder changes. `board` is for packages built into programs and for tests, since the theme commands build their own.

Packing, and any command that builds a `.board`, needs the native libraries. See [native/README.md](../../native/README.md).

`glassdeck monitors` lists monitors, and `glassdeck record <monitor>` records one to `capture.mp4`.

## The keyboard over USB

These commands don't use glassdeckd. They go through the stock keyboard's USB bridge, or straight to the key scanner, to put Glassdeck on a stock keyboard and look after it.

```sh
glassdeck backup create
glassdeck keyboard versions
glassdeck keyboard update
glassdeck keyboard rollback
glassdeck keyboard logs --lines 100
glassdeck scanner version
```

`backup` makes the same checked zips as the app's Keyboard page and keeps them in `%APPDATA%\Glassdeck\backups`. Pass `--folder` if you chose another folder in the app. If `backup create` is interrupted, run it again and it carries on.

`keyboard update` installs `target/packages/glassdeck-bootstrap.ipk` and waits until the new build has been up for a minute. It keeps the old and new builds in `%APPDATA%\Glassdeck\keyboard-updates`, which the app shares, so `keyboard rollback` can put the last working build back. It stops before uploading if the keyboard has no finished backup, or if rolling back wouldn't be possible, and prints why. Use `keyboard update` rather than `keyboard install` for Glassdeck itself, so the build is kept for `rollback`.

`scanner` commands work on the key scanner (the RP2040). `scanner flash` needs `--backup` with a backup of this keyboard, and rejects a UF2 that writes outside the firmware's part of flash. Never copy a `.uf2` onto the boot ROM's drive yourself, because that skips the checks that protect the factory calibration. See [firmware/README.md](../../firmware/README.md).

The package paths default to `target/packages/...` in the current folder, so run these from the repo root after building the packages (see the [main README](../../README.md)), or pass `--package`.

Only one Glassdeck program uses the keyboard over USB at a time. These commands wait for their turn, and while one runs, the app shows the keyboard as busy.

## Testing

```sh
cargo test -p glassdeck
```
