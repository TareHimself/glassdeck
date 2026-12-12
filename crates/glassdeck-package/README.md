# glassdeck-package

The two package formats, `.deck` and `.board`, for backgrounds, widgets and key effects. A `.deck` is what people share and edit. It's a package's source folder packed as it is, and importing one unpacks it back into a folder, so nothing is lost. A `.board` is what the keyboard runs. The app or CLI builds it from a `.deck` when it sends a theme, and nothing imports one.

```sh
glassdeck pack content/widgets/clock                         # writes content/widgets/clock.deck
glassdeck board content/widgets/clock --out clock.board      # packs, then builds the board
```

[schemas/manifest.schema.json](schemas/manifest.schema.json) describes `manifest.json`, and the sample manifests in `content/` name it in `$schema` so editors can check them. Change the schema along with the code.

## Versions

A manifest's `format` goes up only for a change that older manifests would have to be migrated for, such as a new required field.

`API` in `src/api.rs` changes only at a release. Between releases, whenever the Slang module or the Luau types change, glassdeck-slang's `the_api_fingerprint_is_recorded` test fails and prints the new fingerprint to record. That test only compares text, so it misses a change in meaning or a function that starts behaving differently. At a release, pick the version yourself, update `api` in the repo's packages if the change could break them, and build the built-in gradient again.

## Testing

```sh
cargo test -p glassdeck-package
```

The tests need no native libraries, GPU or keyboard.
