# glassdeck

The `glassdeck` command line program, for developers. Some commands change what the keyboard shows by editing the active theme through [glassdeckd](../glassdeckd), which has to be running for them. The rest pack packages on your PC, or work on the keyboard over USB without glassdeckd. Windows only.

From the repo, run it with `cargo run -p glassdeck -- <command>`. Use your own terminal. A program started by a packaged (MSIX) app is refused, because Windows can redirect its `%APPDATA%` to a private copy, and that's where the CLI finds glassdeckd's `api.json`.

## The active theme

Each of these changes one thing in the active theme and pushes the whole theme back to glassdeckd:

```sh
glassdeck bg gradient
glassdeck bg my-background.deck
glassdeck bg stream:monitor-q27g4zd
glassdeck effect none
glassdeck options --widget 0 look.tint "#ff8000"
glassdeck theme my-theme.json --library my-library
```

`bg` (short for `background`) takes `gradient`, a package id glassdeckd already holds, or a `.deck` file. For a `.deck` file, the CLI builds its `.board` and pushes both with the theme. `stream:<name>` sets the stream, which covers the background whenever it's available, and `stream:none` removes it. Setting the stream leaves the background alone, and the other way round. `effect` works the same way for the key effect, with `ring` for the built-in one and `none` for no key effect.

`options` prints the background's options, or a widget's with `--widget N`, where N is the widget's place in the theme. Add a path and a value to set one. Values are typed the way you'd say them, like `on`, `0.5`, `#ff8000` or `ember`, and `--reset` puts an option back to its default. The CLI runs the package's `options.luau` itself, as the app does, so a value the option can't hold is refused before anything is pushed.

`theme` with no file prints the active theme as JSON. With a file, it pushes that theme, building each package it finds in `--library` (the current folder by default) as `<qualified id>.deck`. A package it doesn't find there has to be one glassdeckd already holds.

`glassdeck status` prints the Link, the stream, the background and any blocked packages. `glassdeck streams` lists the streams glassdeckd can show.

## Packing

```sh
glassdeck pack content/widgets/cpu-meter
glassdeck pack my-canvas --watch
glassdeck board my-widget.deck --out my-widget.board
glassdeck convert clip.mp4
```

`pack` checks the package's scripts and shader, then writes `<folder>.deck` unless you pass `--out`. `--watch` only works on canvas folders, and packs again whenever a file in the folder changes. `board` is for packages built into programs and for tests. Nothing imports a `.board`, and the theme commands make their own. `convert` turns a video into `background.local.converted.<name>.deck` in the current folder. It keeps the video as it is when it meets the background spec, and re-encodes it at `--mbps` (12 by default) when it doesn't.

Packing and building a `.board` need the native libraries, and so do `bg`, `effect` and `theme` when they build one from a `.deck`. See [native/README.md](../../native/README.md). The CLI looks in `GLASSDECK_NATIVE` first, then in `target/native` when it runs from `target/debug` or `target/release`, then in its exe's own folder.

`glassdeck monitors` lists monitors with their index and EDID name, and `glassdeck record <monitor>` records one to `capture.mp4`, 10 seconds by default.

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

`backup` uses the same code as the app's Keyboard page, so both make the same checked zips and keep them in `%APPDATA%\Glassdeck\backups`. Pass `--folder` if you chose another folder in the app. If `backup create` is interrupted, run it again and it carries on. `backup list` prints the saved backups. `backup check` checks a backup zip or folder, and `backup import` adds one made elsewhere to the saved ones. With a keyboard plugged in, `backup import` only accepts that keyboard's own backups.

`keyboard update` installs `target/packages/glassdeck-bootstrap.ipk` and waits until the new build has been up for a minute. It keeps the old and new builds in `%APPDATA%\Glassdeck\keyboard-updates`, which the app shares, so `keyboard rollback` can put the last working build back. It stops before uploading if the build on the keyboard isn't saved, or if the new build's Link, formats or API are different, and prints what else has to change. `--no-rollback` and `--version-changes` skip those checks.

`keyboard install` uploads one `.ipk`, which the stock system installs as root. Use `keyboard update` for Glassdeck itself, so the build is saved for `rollback`. `keyboard probe`, `murrine-test`, `display-test` and `screenshot` install a test package and save its report in the current folder, and they never overwrite a report that's already there. `keyboard backup <dir>` backs up only the Linux side.

`scanner` works on the key scanner (the RP2040), from reading its version to flashing and restoring firmware. `scanner flash` refuses a UF2 that writes outside the firmware's part of flash, and needs `--backup` with a backup of this keyboard. Never copy a `.uf2` onto the boot ROM's drive yourself, because that skips the checks that protect the factory calibration. See [firmware/README.md](../../firmware/README.md).

The package paths default to `target/packages/...` in the current folder, so run these from the repo root after building the packages (see the [main README](../../README.md)), or pass `--package`.

Only one Glassdeck program uses the keyboard over USB at a time. The commands that use it wait for their turn, and the app shows that the keyboard is busy instead of waiting.

## Testing

```sh
cargo test -p glassdeck
```
