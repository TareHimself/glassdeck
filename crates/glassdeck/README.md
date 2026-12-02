# glassdeck

The CLI. Most of what reaches the keyboard goes through [glassdeckd](../glassdeckd) over its local API, using the types in [glassdeck-api](../glassdeck-api). Packing, converting, recording and listing monitors run in the CLI itself. Windows only.

## Commands

| Command | What it does |
|---|---|
| `status` | The Link, the stream and the active theme's background |
| `streams` | The streams glassdeckd can show, such as `monitor-q27g4zd` |
| `background [choice]` (alias `bg`) | Shows or sets the active theme's background: `gradient`, a package id glassdeckd already holds, a `.deck` file (pushed with the theme, and the `.board` made from it). `stream:<name>` sets its stream, which covers the background while it's available, and `stream:none` turns it off. Setting one leaves the other as it is. It edits the theme and pushes it |
| `theme [file] [--library dir]` | Shows the active theme as JSON, or pushes a theme file with the packages it names from a library folder (`<qualified id>.deck`, default the current folder), making each one's `.board` |
| `options [--widget N] [path value \| path --reset]` | Shows or sets the theme's background options, or a widget's. It runs the package's `options.luau` here and pushes the theme. Values are typed as you'd say them: `on`, `0.5`, `#ff8000`, `ember` |
| `pack <folder> [--out] [--preview image] [--watch]` | Packs a source folder (with its `manifest.json`) into a `.deck`. Scripts and shaders are checked first, and `--watch` repacks a canvas on every change. A canvas's `.deck` has its Slang source and no compiled code. `--preview` includes a picture, made smaller and without its hidden details |
| `board <deck or folder> --out <file> [--arm-only]` | Makes the keyboard's `.board`, for what's built into programs and for tests. Nothing imports one. `--arm-only` leaves out a canvas's code for Murrine |
| `convert <input>` | Turns a video, or a web page folder or `.html`, into a background `.deck`, written as `background.local.converted.<name>.deck` in the current folder |
| `monitors` | Lists monitors with their index and EDID name |
| `record <monitor>` | Records a monitor to an MP4 |

`options` turns typed text into the JSON value an option's kind takes (`parse_typed`), so the theme only ever holds JSON.

### Straight to the keyboard over USB

These don't go through glassdeckd. They're for getting onto a stock keyboard and looking after its key scanner.

| Command | What it does |
|---|---|
| `backup create \| list \| check \| import` | Whole-keyboard backups. The app uses the same code (`glassdeck_setup::backups`), so both make the same checked zips and keep them in `%APPDATA%\Glassdeck\backups` by default. If you picked another folder in the app, pass it with `--folder`. `check` and `import` take one of those zips, a zip of a backup folder made by hand, or the folder |
| `scanner version \| backup \| check-backup \| bootloader \| reboot \| flash \| restore \| restore-calibration` | The key scanner (RP2040). `--backup` takes any of those, or a folder from `scanner backup`, and only the key scanner's part is checked; see [firmware/README.md](../../firmware/README.md) |
| `keyboard versions` | The stock bridge's bridge, display and OS versions, free space, whether the keyboard has its own backup, and Glassdeck's build |
| `keyboard update` | As the app's Keyboard page does, it installs `target/packages/glassdeck-bootstrap.ipk`, then waits until that build has started and been up for a minute. It stops before uploading if the keyboard's current build isn't saved, or if its versions (Link, `.board`, canvas, Murrine code or API) are different, and says what else has to change. `--no-rollback` and `--version-changes` go ahead anyway |
| `keyboard rollback` | Installs the last build that worked before this one, and waits for it the same way. It's never automatic, as glassdeckd, the app or the library may have to go back too |
| `keyboard save <file.ipk>` | Saves a package to go back to. `update` already saves the ones it installs, in `%APPDATA%\Glassdeck\keyboard-updates`, which the app uses too. Once an update works, only its build and the one before it are kept |
| `keyboard logs` | The end of Glassdeck's own logs on the keyboard: the bootstrap's install, the launcher, the receiver, GPU driver failures (at least the last 160 lines) |
| `keyboard install <file.ipk>` | Uploads one `.ipk` to `/home/root`, where the stock system installs it as root, and waits for it to be picked up. It fails if it can't tell whether it was. Use `keyboard update` for Glassdeck itself |
| `keyboard probe` | Installs `target/packages/glassdeck-probe.ipk` and saves its report as `glassdeck-probe.txt` |
| `keyboard murrine-test` | Installs `target/packages/murrine-test.ipk`, which checks Murrine off-screen, and saves its report as `murrine-test.txt` |
| `keyboard display-test` | Installs `target/packages/display-test.ipk`, which checks off-screen whether the display could turn the decoder's compressed video, and saves its report as `display-test.txt`. It shows nothing on the display |
| `keyboard display-test-on-screen` | Installs `target/packages/display-test-on-screen.ipk`, which has the receiver show test clips on the layer that turns compressed video, for about 10 seconds, and saves its report as `display-test-on-screen.txt`. The receiver has to be from a build that has the test, and it won't run while a video or stream is playing |
| `keyboard screenshot` | Installs `target/packages/glassdeck-screenshot.ipk`, which has the receiver save its widgets and key labels, and saves them as `glassdeck-screenshot.png`. The background is transparent. It's deleted from the keyboard afterwards |
| `keyboard backup <dir>` | Only the Linux side: installs `glassdeck-backup.ipk`, waits for it, downloads every piece into a new folder and checks each partition against its SHA-256 |

`keyboard` only uploads checked `.ipk` files, reads only its own reports, logs and build, and deletes only the last probe, GPU and display test reports and the backup's `DONE` marker.

`keyboard` and `scanner` commands, `backup create` and the part of `backup import` that uses the keyboard take turns with each other and the app (`glassdeck_setup::turn`). They wait for their turn. The app doesn't: it says something else is using the keyboard.

## Native libraries

`pack` needs Slang and the Luau checker; see [native/README.md](../../native/README.md).
