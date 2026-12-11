# glassdeck-luau-check

Luau's strict-mode type checker, for checking a package's scripts against the Glassdeck API. The CLI uses it when packing, and the desktop app uses it for the problems its editors show. Host only.

It loads `glassdeck_luau_check` (a `.dll` on Windows, a `.so` elsewhere) at run time with `libloading`. That library is the C++ wrapper over Luau's Analysis library in [native/glassdeck-luau-check-native](../../native), built with the other native libraries by `native/build.py` (see [native/README.md](../../native/README.md)).

```rust
let checker = LuauChecker::load(&native_folder)?;
let problems = checker.check(&definitions, LuauFile { name: "host.luau", text: &source })?;
```

Each problem is one line, `name:line:column: message`, and an empty list means the script checks clean. The API's definition files are in `definitions`, included from `crates/glassdeck-luau/types`. `ScriptApi::files` there lists which of them each script gets, in the order they load, along with the types made from the package itself, such as its options and messages. glassdeck-slang's `ScriptTypes` fills those in, and glassdeck-docs documents the files from the same list.

The status codes in `src/lib.rs` mirror `GdLuauStatus` in `glassdeck_luau_check.h`, so change both together.

There are no tests here. glassdeck-messages' `tests/luau.rs` loads the checker from `target/native` and skips when it isn't built, and glassdeck-slang's ignored tests load it from `GLASSDECK_NATIVE` or `target/native`.
