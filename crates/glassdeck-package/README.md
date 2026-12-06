# glassdeck-package

The two package formats, `.deck` and `.board`, for backgrounds, widgets and key effects. The desktop app, the CLI and glassdeckd use it on the host, and glassdeck-receiver and glassdeck-gpu use it on the keyboard.

A `.deck` is what people share and edit. It's a package's source folder, packed as it is: `manifest.json`, the package's main file (a background's video or PNG, a canvas's `canvas.slang`, a shader effect's `effect.slang`), any of `keyboard.luau`, `options.luau`, `host.luau` and `bridge.luau`, a widget's or script effect's files under `assets/keyboard/` and `assets/host/`, and an optional `LICENSE`. Importing a `.deck` checks it and unpacks it back into a folder, so nothing is lost.

A `.board` is what the keyboard runs. The app or CLI builds it from a `.deck` on your PC when it pushes a theme, and nothing imports one. It leaves out what only the host uses, which is `options.luau`, `host.luau`, `assets/host/` and `LICENSE`. A canvas or shader effect has its code compiled for both GPU drivers in place of its Slang. The PNGs in `assets/keyboard/` are stored as zstd-compressed ASTC under the same names, and sprite sheets are cut again into padded slots.

A board's manifest has one field a deck's doesn't, `deck`, the digest of the `.deck` it was built from. That field is how the two formats are told apart, whatever the file is called, and `Board::was_made_from` compares it.

## From a folder to a .deck

```sh
glassdeck pack content/widgets/clock                         # writes content/widgets/clock.deck
glassdeck board content/widgets/clock --out clock.board      # packs, then builds the board
```

`glassdeck pack` checks a folder before it packs it. A canvas or shader effect goes through glassdeck-slang, which compiles its shader and type-checks its scripts, and any other package with an `options.luau` or `host.luau` has those type-checked. Then `pack_folder` writes `manifest.json` first, followed by the files the package's kind can hold, unchanged. It leaves out blank scripts (only whitespace and comments), links, and anything else in the folder, such as notes or a `video.json`.

A folder's manifest can leave out `details` until it's packed, as a video's details aren't known while it converts. The fields are described in [schemas/manifest.schema.json](schemas/manifest.schema.json), and the sample manifests in `content/` name it in `$schema` so editors can check them.

## What would catch you out

- Both formats are a ZIP of stored entries, each aligned to 4 KB, with no ZIP64. Entries are read in place, never extracted, and a package is always replaced whole.
- Each format lists what it can hold, and a package with anything else doesn't open. A `.deck` can't carry compiled code, and a `.board` can't carry `host.luau` or `options.luau`.
- `Deck::unpack` refuses entry names Windows can't use as plain files, such as `a:b`, `CON` or a name ending in a dot.
- `content_hash` is the same for a folder and the `.deck` packed from it. It ignores `$schema`, `preview_at`, the order of the manifest's fields, and blank scripts. The app and glassdeckd compare it to find the packages that changed since the last Apply.
- `keyboard_build` holds the `build.json` that `device/build-ipk.py` installs with each keyboard build. It lists the versions that have to match between the keyboard and your PC: the Link, the `.board` and canvas `format`s, the Murrine code fingerprint (`MURRINE_CODE`) and the API. The keyboard's driver loads a board's Murrine code only when its fingerprint matches its own.

## Versions

A manifest's `format`, and each kind's `details` `format`, goes up only for a change that older manifests would have to be migrated for, such as a new required field. Glassdeck ignores unknown fields, so an optional field that an older Glassdeck can safely skip doesn't need a new `format`. The JSON schema is stricter, so editors still catch typos. Update its numbers along with the code.

`api` is the API version a package with a script or shader is written for. It covers the `glassdeck` Slang module and the Luau APIs of all four scripts. A package runs when its `api` has the same breaking numbers as this build's `API` under Cargo's semver rule (before 1.0, the same minor number). One made for an older API is tried, and if it crashes, that exact `.deck` is blocked until it's edited or the API changes. A call that runs out of time doesn't count as a crash. A package made for a newer API doesn't open.

`API` in `src/api.rs` changes only at a release. Before 1.0, a change that could break a package goes from `0.3.x` to `0.4.0`, and anything else bumps the patch number. Between releases a build's API is `API+API_FINGERPRINT`, such as `0.3.4+65cd328d`, and a glassdeck-slang test fails with the new fingerprint to record whenever the Slang module or the Luau type files change. That test compares text only, so a change in meaning, or a function that starts behaving differently, gets past it. At a release, pick the version yourself, update `api` in the repo's packages if the change could break them, and build the built-in gradient again.

## Testing

```sh
cargo test -p glassdeck-package
```

The tests need no native libraries, GPU or keyboard.
