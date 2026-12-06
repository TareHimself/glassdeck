# glassdeck-docs

Reads the Luau type files in `crates/glassdeck-luau/types` into a reference of every global, type, field and method, with its signature, the comment above it and the scripts that get it. The docs site's reference pages are built from it, and so is the hover text in the desktop app's editors.

The `site` command writes the docs site's Markdown, a reference page for each global or type plus the hand-written pages in `docs/` with their samples filled in:

```sh
cargo run -p glassdeck-docs -- site --root . --out apps/docs/src/content/docs/main
```

`apps/docs` runs it before `pnpm dev` and `pnpm build` (see [apps/docs/README.md](../../apps/docs/README.md)). It only clears an `--out` folder it made itself, marked by a `.made-by-glassdeck-docs` file.

The app calls `luau_lsp_docs` to write the docs file it passes to luau-lsp, so hovering a built-in or picking it from completions shows its comment.

## Writing pages in docs/

A page in `docs/` can pull in code from the repo and link the reference:

```md
<!-- sample content/widgets/clock/options.luau -->
<!-- sample content/widgets/clock/keyboard.luau script.on_draw -->
<!-- package content/widgets/clock clock.png keyboard.luau -->
<!-- luau -->
See [ui:text](ref:Ui:text) and the [options guide](page:guides/options).
```

`sample` inserts a `.luau`, `.json` or `.slang` file as a code block, or only the top-level statement that starts with its second word. `package` puts a picture from `docs/pictures/` beside the list of a sample's script tabs, with one tab marked. `luau` inserts the table of Luau's own functions that scripts get. A `ref:` link goes to an item in the reference, and a `page:` link to another page.

## What would catch you out

- Every item in the type files needs a comment above it. `every_item_has_a_doc_comment` fails otherwise and lists each one.
- A type file no script gets is an error, so a new one has to be added to `Script::files`. That list has to match glassdeck-slang's `ScriptTypes::definitions`, and a test there checks it.
- Every item has to appear on one of the reference pages listed in `src/site.rs`, or the site doesn't build.
- The parser reads only the syntax the type files use. Any other line is an error at its line, and so is a field type split over lines or a comment with nothing under it.

## Testing

```sh
cargo test -p glassdeck-docs
```

`the_repos_docs_build` builds the whole site from the repo, so a sample path in `docs/` that doesn't exist, or a link to a missing item or page, fails here too.
