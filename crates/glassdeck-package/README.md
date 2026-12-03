# glassdeck-package

The two package formats, for backgrounds (video, web, canvas or image) and widgets. Used on both sides.

| | `.deck` (`Deck`) | `.board` (`Board`) |
|---|---|---|
| For | Sharing and editing | The keyboard |
| `manifest.json` | The same as in its source folder | Made from the `.deck`'s, with its digest as `deck`, which only a board has |
| A canvas's shaders | `canvas.slang` only | Compiled code only, for each GPU driver |
| Scripts | All four | `keyboard.luau` and `bridge.luau` |
| Resources | Both halves' | `assets/keyboard/` |
| Optional | `LICENSE` | |
| Made by | `pack_folder`, `glassdeck_slang::pack` and glassdeck-convert | `Deck::write_board`, when a theme is applied or pushed |

**Nothing imports a `.board`, so its code always comes from this PC's compilers.** Each format has a list of what it can hold (`Format`), and a package with anything else doesn't open. So a `.deck` can't have compiled code. Whether its manifest has `deck` says which a file is, whatever its name.

Both are a ZIP of stored entries only, each aligned to 4 KB (`ALIGNMENT`), no ZIP64. Entries are read in place, never extracted.

## Types

| Type | Role |
|---|---|
| `Package<F>` | An open `Deck` or `Board`: `open(path)`, `built_in(bytes)` for one built into a program, `manifest`, `entry`, `read_entry`, `read_range`, and the scripts and resources by name. Only a `Deck` has `options_script` and `host_script`. `file_name`, `check_file_name` and `is_file` are for the format's file names |
| `Deck::write_board(out, compile)` | Writes the keyboard's `.board`. `compile` turns a `CanvasSource` into `CanvasCode`, and is only called for a canvas |
| `Board::was_made_from(deck)` | Whether it was made from that exact `.deck`, including the files the keyboard doesn't get. `Deck::digest` is what it compares |
| `content_hash(folder)`, `Deck::content_hash` | Whether two copies run and show the same thing. It covers the manifest's values, except `$schema` and `preview_at`, and the files in a `.deck`, as they are, except blank scripts. A folder's is the same as its `.deck`'s, and the order of the manifest's fields doesn't matter |
| `PackageWriter<F>` | `create(path, manifest)` (kept as it is, once it parses), `add_bytes`, `add_file`, `finish` |
| `EntryReader` | `Read` over one entry |
| `Manifest` | What both formats say: `id` (`PackageId`), `title`, `version`, and `type` with its `details` (`Kind`). `about()` has what only one says: a deck's `DeckManifest`, or a board's `MadeFrom` |
| `Kind` | `Background(Content)` or `Widget(WidgetSize)` |
| `Content` | `Video` (`file` and its `VideoFormat`: H.264 or HEVC at 1920x1080), `Web` (`entry` plus `properties`), `Canvas` (`SourceCanvas`, with nothing more to say, in a `.deck`, and `Canvas` in a `.board`), `Image` (`file`, a JPEG at the panel's size) |
| `WidgetSize` | `size`, plus optional `min` and `max` (`Resize`) |
| `PackageId` | `{tld}.{entity}.{name}` in lowercase, such as `local.user.clock`: what a package calls itself. Unique within its type |
| `QualifiedId` | `{type}.{id}`, such as `widget.local.user.clock`: what Glassdeck keys packages by, and their file names |
| `check(ProbedVideo)` | Whether a video meets the background spec, as `VideoFormat` or `SpecMismatch` |

Scripts are found by file name: `keyboard.luau`, `options.luau`, `host.luau`, `bridge.luau`.

### Canvases

A canvas's `.deck` holds `canvas.slang` and its scripts. Its `.board` holds what they compile to, so the keyboard runs it without Slang:

- `details` (`Canvas`): `scale`, `frame_rate`, the `[Inputs]` fields (`InputField`, `InputKind`), `targets` (`RenderTarget`: name, scale, `TargetFormat`, feedback) and `passes` (`Pass`: the target it writes). At most `MAX_PASSES` and `MAX_TARGETS`, 4 each.
- `shader.essl`, one `pass{n}.essl` per pass (`pass_shader(n)`): GL shaders for ARM's driver (`ArmCode`).
- `murrine/` (`MurrineCode`), if it could be compiled: code for Murrine. `info.json` has the Murrine code's fingerprint (`MURRINE_CODE`, from the two Murrine compilers') and how many functions there are. Each has `{n}.json`, `{n}.vert.bin` and `{n}.frag.bin`, and `{n}.pilot.bin` if its JSON has a `pilot`, passes first. `MurrineCode::read` refuses another version, missing parts, or files over 1 MB. `Program::parse` in murrine checks the GPU. `glassdeck-gpu --driver murrine` reads it.
- `CanvasFiles::read`: what the keyboard renderer needs.

## Source folders

| Item | Role |
|---|---|
| `DeckManifest` | A folder's and its `.deck`'s `manifest.json` (`MANIFEST`). A folder can leave out `details` until it's packed, as they aren't known while a video converts. `api` is only checked when it's packed or opened, so a folder for another version can still be edited |
| `write_details` | A kind's `details`, with their `format` |
| `new_manifest` | A new package's `manifest.json` |
| `pack_folder(folder, out)` | Pack any folder: `manifest.json` and the files its kind can have, unchanged. It leaves out blank scripts, links and everything else, such as `video.json`. Canvases use `glassdeck_slang::pack` to be checked first |
| `Deck::unpack(folder)` | The opposite, into a new folder. It refuses names that aren't plain files on Windows, such as `a:b` and `CON` |
| `Preview` | A JPEG or PNG for a `.deck`, which must be drawn from pixels so it has no hidden details |
| `read_script`, `is_blank_script` | A script from a source folder; a blank one (only whitespace and comments) is the same as a missing one |

**A `.deck` is its source folder, packed.** Importing one only checks and unpacks it, so nothing is lost. `manifest.json` has:

| Field | |
|---|---|
| `format` | How the manifest is laid out (1) |
| `api` | The API version it's made for, such as `0.1.0`. Only needed with a script or shader. Saving a package that works in its editor sets this to the app's version |
| `id`, `title`, `version` | |
| `author`, `description`, `license` | Optional. `license` is a name, such as `MIT`, and `LICENSE` can have the full text |
| `type`, `details` | A widget's sizes, or a background's `content`: `canvas`, `video`, `image` or `web`, with its fields. Each kind's `details` have their own `format` (all 1), and a canvas's is separate in a `.board` |
| `preview_at` | Optional: seconds into a canvas or video for the app's still |

### Changing a `format`

**Only raise a `format` for a change that older manifests would have to be migrated for**, such as a new required field. Glassdeck ignores fields it doesn't know, so adding an optional one doesn't need it, as long as an older Glassdeck can safely ignore it. The manifest's and each kind's `details` go up separately. The JSON schema is stricter, so editors still point out typos. Change its numbers too.

### API versions

`api` covers the `glassdeck` Slang module and the APIs of all four scripts. `API` is this build's, and Cargo's rule says what it promises to run:

| A package's `api` | What happens |
|---|---|
| Promised, such as `0.2.0` on `0.2.3` | It runs |
| Older, such as `0.2.0` on `0.7.0` | It's tried. If it crashes, that exact version is blocked (`Unpromised`, `BlockList`), until it's edited or the API changes. A call that takes too long isn't a crash (`glassdeck_luau::is_crash`) |
| Newer | It doesn't open (`check_api`) |

A board without scripts doesn't use the API, as its shaders are already compiled. It can still be blocked if its `host.luau` crashes.

| Change to any part of the API | Before 1.0 | From 1.0 |
|---|---|---|
| Could break a package | `0.1.0` to `0.2.0` | `1.2.0` to `2.0.0` |
| Adds something | `0.1.0` to `0.1.1` | `1.2.0` to `1.3.0` |
| Only fixes a bug | `0.1.0` to `0.1.1` | `1.2.0` to `1.2.1` |

**`API` changes only at a release**, by the table above; packages declare a release. Between releases, a build's API is `API+API_FINGERPRINT` (`0.3.4+307f5dea`), and a test in glassdeck-slang fails when the Slang module or the Luau API types change, saying the new `API_FINGERPRINT` to record. **It can't tell what a change means, or notice one that isn't in those files**, such as a function that starts working differently, so at a release, choose the version yourself, check the repo's packages, update their `api` if the change could break them, and build the gradient again.

Its JSON schema is `schemas/manifest.schema.json`. Nothing in a `.deck` says what file or folder it was made from.

## Resources

`Resource` = `ResourceKind` (`Keyboard` or `Host`) + `ResourceName`. A name resolves only inside its package's `assets/<kind>/`. `literal_resources(script)` finds the names a script uses.
