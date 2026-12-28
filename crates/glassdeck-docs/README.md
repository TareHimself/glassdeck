# glassdeck-docs

Builds the script API reference from the Luau type files in `crates/glassdeck-luau/types`. The docs site's reference pages come from it, and so does the hover text in the desktop app's editors.

The `site` command writes the docs site's Markdown, the reference pages plus the hand-written pages in `docs/` with their samples filled in. `apps/docs` runs it before `pnpm dev` and `pnpm build` (see [apps/docs/README.md](../../apps/docs/README.md)).

```sh
cargo run -p glassdeck-docs -- site --root . --out apps/docs/src/content/docs/main
```

It only clears an `--out` folder it wrote itself, and stops with an error on any other folder that already exists.

## Writing pages in docs/

A page in `docs/` pulls in code from the repo with HTML comments, and links the reference with `ref:` and `page:` links.

```md
<!-- sample content/widgets/clock/config.luau -->
<!-- sample content/widgets/clock/keyboard.luau script.on_draw -->
<!-- package content/widgets/clock clock.png keyboard.luau -->
<!-- luau -->
<!-- keys -->
See [ui:text](ref:Ui:text) and the [options guide](page:guides/options).
```

`sample` inserts a whole file, or with a second word only the statement that starts with it. `package` shows a picture from `docs/pictures/` beside a sample's script tabs. `luau` inserts the table of Luau's own functions that scripts get, and `keys` every key's id.

## Testing

```sh
cargo test -p glassdeck-docs
```

The tests build the whole site from the repo, so a sample path that doesn't exist, a link to a missing item or page, or an item with no comment above it fails here.
