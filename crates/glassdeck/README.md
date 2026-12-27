# glassdeck

The `glassdeck` command line program, for developers. It only runs on Windows. The theme, status and stream commands go through [glassdeckd](../glassdeckd), so it has to be running for those. The rest pack packages on your PC or work on the keyboard over USB, without glassdeckd.

From the repo, run it with `cargo run -p glassdeck -- <command>`, and add `--help` to any command for its options. Commands that save files in Glassdeck's folder, such as `keyboard update` and `backup create`, are best run from your own terminal. When a packaged (MSIX) app starts them, Windows can put those files in that app's private copy of `%APPDATA%`, where the desktop app can't find them.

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

`bg` and `effect` take a package glassdeckd already has, or a `.deck` file. `bg stream:<name>` shows that stream over the background whenever the stream is running, and leaves the background as it was. `bg stream:none` turns the stream off.

`options` prints the background's options, or a widget's with `--widget N` (its place in the theme, counting from 0). Add a name and a value to set one, as in the example. The value is checked against the package's `config.luau` before anything is sent. `glassdeck status` prints whether the keyboard is connected, what it's showing, and any blocked packages.

## Connecting an AI

`glassdeck mcp` is an MCP server for AI programs such as Claude Code. It passes each tool call to the Glassdeck app, so the app has to be open. The [guide](../../docs/guides/ai.md) shows how to add it.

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

`scanner` commands work on the key scanner (the RP2040). `scanner flash` needs `--backup` with a backup of this keyboard, and rejects a UF2 that isn't Glassdeck's key scanner firmware or that writes outside the firmware's part of flash. Never copy a `.uf2` onto the boot ROM's drive yourself, because that skips the checks that protect the factory calibration. See [firmware/README.md](../../firmware/README.md).

The package paths default to `target/packages/...` in the current folder, so run these from the repo root after building the packages (see the [main README](../../README.md)), or pass `--package`.

Only one Glassdeck program uses the keyboard over USB at a time. These commands wait for their turn, and while one runs, the app shows the keyboard as busy.

## Testing

```sh
cargo test -p glassdeck
```
