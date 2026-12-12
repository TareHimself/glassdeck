# glassdeck-luau

The Luau runtime that every Glassdeck script runs in, on your PC and on the keyboard. It builds Luau from source through `mlua`, so it needs no native libraries. The [docs site](https://tarehimself.github.io/glassdeck/) documents what scripts can call, and the API's types are in `types/*.d.luau`.

## Changing the API

- Scripts get only the Luau globals listed in `src/standard.rs`, and everything else is removed. A test fails when a new Luau adds a global, so nothing reaches scripts by accident.
- A built-in or API function can't be stopped while it runs, so each one has to be quick whatever it's passed. That's why Luau's own `string.find`, `string.split` and `table.sort` are replaced.
- Every item in `types/` needs a comment above it, because that comment becomes its docs. glassdeck-docs fails its test otherwise.
- The `script` types extend each other as extern types instead of using `A & B`, because luau-lsp drops the docs of fields reached through `&`.
- Any change to a type file changes the API fingerprint, and glassdeck-slang's tests fail until you record it. See [glassdeck-package](../glassdeck-package/README.md#versions).

## Testing

```sh
cargo test -p glassdeck-luau
```
