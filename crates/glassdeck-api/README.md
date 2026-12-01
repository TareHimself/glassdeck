# glassdeck-api

The types glassdeckd's local API sends and takes, shared by glassdeckd, the `glassdeck` CLI and the desktop app. It has no I/O beyond finding `api.json`.

## Reaching the API

glassdeckd listens on `127.0.0.1` at a random port and writes `%APPDATA%\Glassdeck\glassdeckd\api.json` (`ApiFile`) with the port, the stream port (for [glassdeck-stream](../glassdeck-stream)) and a token. Every request carries `Authorization: Bearer <token>`.

## Routes

| Route | Takes | Answers |
|---|---|---|
| `GET /status` | | `Status` |
| `GET /streams` | | `Streams` |
| `GET /streams/{name}/snapshot` | | a JPEG of the stream now |
| `POST /streams/{name}/whep` | an SDP offer | an SDP answer (201, with the session's URL in `Location`): a WebRTC preview of the stream (WHEP) |
| `DELETE /streams/{name}/whep/{session}` | | ends that preview |
| `GET /theme` | | `Theme` |
| `PUT /theme` | `ThemePush` | `ThemeApplied` |
| `GET /events` | | server-sent `Event`s |

- **A `Theme` is one whole setup:** `format` 1, `background` (`{package, options}`), an optional `stream` shown whenever it's available, and `widgets`, each `{package, x, y, w, h, options}`. Packages are named by id.
- **glassdeckd is a bridge.** The app keeps the library. A `ThemePush` carries the theme and, for each package glassdeckd doesn't already hold, the paths of its `.deck`, whose host side glassdeckd runs, and of the `.board` the client made from it, which the keyboard gets. glassdeckd keeps copies of only the active theme's packages (in `active_packages()`, `%APPDATA%\Glassdeck\glassdeckd\active`), and the keyboard keeps the same set.
- **`PUT /theme` makes a theme the active one,** and glassdeckd acts only on what changed. `ThemeApplied` says where its stream got to (`ShowState`, including `unavailable`).
- **`applied` is what the last `PUT /theme` that worked put in place:** each package's content hash, and whether the keyboard has it (`null` until it says what it has). A client compares the hash with its library's copy.
- **Options values are JSON:** a number, a boolean or a string, with colours as `#rrggbbaa`. The panel types (`OptionsView`) are for the app, which runs `options.luau` itself.
- **`/events` first sends `Event::Status` with everything,** then one event per change: link, stream, theme, streams, blocked, applied. A client that falls behind gets `Event::Status` again.

## Errors

A refusal answers with `ApiError { code, error }` and the HTTP status its `ErrorCode` names.

| Code | HTTP | When |
|---|---|---|
| `unauthorized` | 401 | No token, or the wrong one |
| `bad_request` | 400 | The body or a parameter doesn't parse, or the value doesn't fit the option |
| `not_found` | 404 | No such route, stream, widget or option |
| `method_not_allowed` | 405 | The route exists, but not with that method |
| `conflict` | 409 | Busy with something that has to finish first |
| `unavailable` | 503 | The keyboard isn't connected |
| `internal` | 500 | Anything else |

## TypeScript

The types derive `specta::Type`. The desktop app ([apps/desktop](../../apps/desktop)) exports them, with its own commands and events, to `apps/desktop/src/bindings.ts` through tauri-specta.
