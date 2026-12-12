# glassdeck-api

The types glassdeckd's local API sends and takes. glassdeckd, the `glassdeck` CLI and the desktop app all build against this crate, so they read and write the same JSON.

glassdeckd listens on `127.0.0.1` at a random port, and writes the port and a token to `%APPDATA%\Glassdeck\glassdeckd\api.json`. Send the token with every request as `Authorization: Bearer <token>`.

The desktop app's `src/bindings.ts` is generated from these types, and the app's tests fail while it's out of date. After changing a type here, run the app once with `pnpm tauri dev` and commit the new `bindings.ts`.

```sh
cargo test -p glassdeck-api
```
