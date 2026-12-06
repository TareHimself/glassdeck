# Docs site

The scripting docs, published at https://tarehimself.github.io/glassdeck/. It's an Astro Starlight site. Every push to main builds and publishes it (`.github/workflows/docs.yml`), and pull requests that change the docs or their sources build it without publishing.

```sh
pnpm install
pnpm dev       # http://localhost:4321/glassdeck/
pnpm build     # then pnpm preview, to try search
```

Search only works in a build. Both commands first run `glassdeck-docs site` through cargo, so you need Rust as well as Node 22.12 or later, which the pinned Astro 7.3.8 needs.

## Where the pages come from

`glassdeck-docs site` writes the pages into `src/content/docs/main/` on every run, replacing what was there. That folder isn't committed, so edit the sources instead.

- The reference pages, one per global or type, come from the Luau type files in `crates/glassdeck-luau/types` and the comments above each item.
- The guides, the home page and the Luau built-ins page are Markdown in the repo's `docs/` folder, with pictures in `docs/pictures/`. The built-ins page fills in its table from the standard library list in `crates/glassdeck-luau/src/standard.rs`.

A guide includes code straight from `content/` with a comment such as `<!-- sample content/widgets/clock/keyboard.luau script.on_draw -->`, so the code it shows is code that packs. It links a reference item as `ref:Ui:text` and another page as `page:guides/options`. An unknown sample, item or page fails the build, and `cargo test -p glassdeck-docs` builds the repo's own docs, so a guide can't point at something that's gone.
