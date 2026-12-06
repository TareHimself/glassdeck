# glassdeck-api

The types glassdeckd's local API sends and takes. glassdeckd, the `glassdeck` CLI and the desktop app all build against this crate, so they read and write the same JSON. Its only I/O is finding `api.json`.

glassdeckd listens on `127.0.0.1` at a random port, and writes the port, a token and the stream port for [glassdeck-stream](../glassdeck-stream) to `%APPDATA%\Glassdeck\glassdeckd\api.json` (`ApiFile`). Send the token with every request as `Authorization: Bearer <token>`. The file also has a `format` number, and the CLI refuses an `api.json` whose format isn't its own `API_FORMAT_VERSION`.

`GET /status` returns everything at once, and `GET /events` is a server-sent event stream that starts with the same status and then sends one event per change. A client that falls behind gets the whole status again. `GET /theme` returns the active theme, and `PUT /theme` replaces it. `GET /streams` lists the streams a theme can show, and `/streams/{name}/snapshot` and `/streams/{name}/whep` return a JPEG or a WebRTC preview of one. The crate docs have the full route list.

A `Theme` holds the background, an optional stream that covers it whenever the stream is available, an optional key effect and the placed widgets. Each one names a package by qualified id and carries its chosen options as JSON values, with colours as `#rrggbbaa`. `PUT /theme` takes a `ThemePush`, which is the theme plus the paths of the `.deck` and `.board` of each package glassdeckd doesn't already hold. The client builds the `.board` from the `.deck`. glassdeckd acts only on what changed from the running theme, and keeps copies of only the active theme's packages.

`Status.applied` lists the content hash of each package the last push put in place, and whether the keyboard has it, which is `null` until the keyboard reports what it holds after connecting. The app compares those hashes with its library's copies to turn Apply on when they differ.

A refusal returns an `ApiError` with a `code` and the HTTP status for that code. Its `error` text is meant to be shown to the user as it is. `conflict` (409) means glassdeckd is busy with something that has to finish first, and `unavailable` (503) means the keyboard isn't connected.

The types derive `specta::Type`. A debug build of the desktop app writes them, with its own commands and events, to `apps/desktop/src/bindings.ts`, and its tests fail while that file is out of date. After changing a type here, run the app once with `pnpm tauri dev` and commit the new `bindings.ts`.

```sh
cargo test -p glassdeck-api
```
