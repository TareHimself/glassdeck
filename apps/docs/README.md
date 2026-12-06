# Docs site

The scripting docs. The reference pages are made from `crates/glassdeck-luau/types`, and the guides are in `docs/`.

```sh
pnpm install
pnpm dev       # http://localhost:4321/glassdeck/
pnpm build     # with search; then pnpm preview
```

Both run `glassdeck-docs site` first, so they need cargo. Search only works in a build.

Every push to main publishes the site to https://tarehimself.github.io/glassdeck/ (`.github/workflows/docs.yml`). Pull requests that change the docs build it without publishing.

Astro is pinned to 7.3.8, the newest that runs on Node 22.12; later Astro 7 releases need Node 22.23.4.
