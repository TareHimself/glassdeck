# glassdeck-luau-check

Luau's strict-mode type checker, for checking a package's scripts against the Glassdeck API. The CLI runs it when packing, and the desktop app runs it for the problems its editors show. Only the PC uses it.

It loads `glassdeck_luau_check` (a `.dll` on Windows, a `.so` elsewhere) at run time, so that library has to be built first. It's the C++ wrapper over Luau's Analysis library in [native/glassdeck-luau-check-native](../../native), and `native/build.py` builds it with the other native libraries (see [native/README.md](../../native/README.md)).

The status codes in `src/lib.rs` mirror `GdLuauStatus` in `glassdeck_luau_check.h`, so change both together.

## Testing

This crate has no tests of its own. glassdeck-messages' `tests/luau.rs` loads the checker from `target/native` and skips when it isn't built, and glassdeck-slang's ignored tests load it from `GLASSDECK_NATIVE` or `target/native`.
