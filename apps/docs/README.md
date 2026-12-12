# Docs site

The scripting docs, an Astro Starlight site published at https://tarehimself.github.io/glassdeck/. Every push to main builds and publishes it (`.github/workflows/docs.yml`), and pull requests that change the docs or their sources build it without publishing.

```sh
pnpm install
pnpm dev       # http://localhost:4321/glassdeck/
pnpm build     # then pnpm preview, to try search
```

Search only works in a build. `pnpm dev` and `pnpm build` both run `glassdeck-docs site` through cargo first, so you need Rust as well as Node 22.12 or later.

## Where the pages come from

`glassdeck-docs site` writes the pages into `src/content/docs/main/` on every run, replacing what was there. That folder isn't committed, so edit the sources instead.

- The reference pages, one per global or type, come from the Luau type files in `crates/glassdeck-luau/types` and the comments above each item.
- The guides, the home page and the Luau built-ins page are Markdown in the repo's `docs/` folder, with pictures in `docs/pictures/`. The built-ins page fills in its table from the standard library list in `crates/glassdeck-luau/src/standard.rs`.

A guide pulls its code straight from `content/`, so the docs always show the samples as they are, and a sample, item or page that's gone fails the build. [glassdeck-docs](../../crates/glassdeck-docs/README.md#writing-pages-in-docs) shows how a page pulls them in.
