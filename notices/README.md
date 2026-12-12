# notices

`notices.py` writes a `NOTICES.md` for each build Glassdeck ships: the Windows build (the app, glassdeckd and the CLI), the keyboard's programs and the key scanner's firmware. It lists the code from other projects in that build, with each licence's text.

## Check the licences

You need `cargo about` (`cargo install cargo-about --locked --features cli`) and the app's packages (`pnpm install` in `apps/desktop`).

```sh
python notices/notices.py check
```

CI runs this on every push. It fails when a crate or JavaScript package comes under a licence that isn't in `about.toml`'s `accepted` list, or when a crate's folder holds a licence file that `VENDORED` in `notices.py` doesn't name.

## Write a build's notices

The desktop notices cover the native libraries too, so build those first with `native/build.py`. Their licences come from `target/native/licenses`.

```sh
python notices/notices.py write desktop --out target/notices/desktop/NOTICES.md
python notices/notices.py write keyboard --out target/notices/keyboard/NOTICES.md
python notices/notices.py write scanner --out target/notices/scanner/NOTICES.md
```

## When it fails

- If a licence isn't accepted and it lets us ship the code in a program, add it to `accepted`. If it doesn't, drop the dependency.
- A licence file that `VENDORED` doesn't name means someone copied another project's code into a crate. Add the licence file to `VENDORED` with the project's name, and to the License table in the main README.
- A native file that `NATIVES` doesn't name means a native build ships a new file. Add it to the `Native` it comes from, or add a `Native` naming the silo package whose licences cover it.
