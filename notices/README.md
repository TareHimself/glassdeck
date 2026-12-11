# notices

Writes `NOTICES.md` for each build Glassdeck ships: the desktop zip, the keyboard's packages and the key scanner's firmware. It lists the code from other projects in that build, with each licence's text.

## Check the licences

```sh
python notices/notices.py check
```

CI runs this on every push. It fails when a crate or JavaScript package comes under a licence that isn't in `about.toml`'s `accepted` list, or when a crate's folder holds a licence file that `VENDORED` in `notices.py` doesn't name.

You need `cargo about` (`cargo install cargo-about --locked --features cli`) and the app's packages (`pnpm install` in `apps/desktop`).

## Write a build's notices

```sh
python notices/notices.py write desktop --out target/notices/desktop/NOTICES.md
python notices/notices.py write keyboard --out target/notices/keyboard/NOTICES.md
python notices/notices.py write scanner --out target/notices/scanner/NOTICES.md
```

The desktop notices cover the native libraries too, so build those first with `native/build.py`. Their licences come from `target/native/licenses`.

## When it refuses

- **A licence that isn't accepted.** If the licence lets us ship the code in a program, add it to `accepted`. If it doesn't, drop the dependency.
- **A licence file `VENDORED` doesn't name.** Someone copied another project's code into a crate. Add the licence file to `VENDORED` with the project's name, and to the License table in the main README.
- **A native file `NATIVES` doesn't name.** A native build ships a new file. Add it to the `Native` it comes from, or add a `Native` naming the silo package whose licences cover it.
