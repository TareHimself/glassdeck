# glassdeck-package

The two package formats, for backgrounds (video, web, canvas or image) and widgets. Used on both sides.

| | `.deck` (`Deck`) | `.board` (`Board`) |
|---|---|---|
| For | Sharing and editing | The keyboard |
| Manifest | `deck.json`, the same as in its source folder | `manifest.json`, with the digest of the `.deck` it was made from |
| A canvas's shaders | `canvas.slang` only | Compiled code only, for each GPU driver |
| Scripts | All four | `keyboard.luau` and `bridge.luau` |
| Resources | Both halves' | `assets/keyboard/` |
| Optional | `LICENSE`, and `preview.jpg` or `preview.png` | |
| Made by | `pack_folder`, `glassdeck_slang::pack` and glassdeck-convert | `Deck::write_board`, when a theme is applied or pushed |

**Nothing imports a `.board`, so its code always comes from this PC's compilers.** Each format has a list of what it can hold (`Format`), and a package with anything else doesn't open. So a `.deck` can't have compiled code. Its manifest says which format a file is, whatever its name.

Both are a ZIP of stored entries only, each aligned to 4 KB (`ALIGNMENT`), no ZIP64. Entries are read in place, never extracted.

## Types

| Type | Role |
|---|---|
| `Package<F>` | An open `Deck` or `Board`: `open(path)`, `built_in(bytes)` for one built into a program, `manifest`, `entry`, `read_entry`, `read_range`, and the scripts and resources by name. Only a `Deck` has `options_script` and `host_script`. `file_name`, `check_file_name` and `is_file` are for the format's file names |
| `Deck::write_board(out, compile)` | Writes the keyboard's `.board`. `compile` turns a `CanvasSource` into `CanvasCode`, and is only called for a canvas |
| `Board::was_made_from(deck)` | Whether it was made from that exact `.deck`, including the files the keyboard doesn't get. `Deck::digest` is what it compares |
| `PackageWriter<F>` | `create(path, manifest)` (kept as it is, once it parses), `add_preview`, `add_bytes`, `add_file`, `finish` |
| `EntryReader` | `Read` over one entry |
| `Manifest` | What both formats say: `id` (`PackageId`), `title`, `version`, and `type` with its `details` (`Kind`). `about()` has what only one says: a deck's `DeckSource`, or a board's `MadeFrom` |
| `Kind` | `Background(Content)` or `Widget(WidgetSize)` |
| `Content` | `Video` (`file` and its `VideoFormat`: H.264 or HEVC at 1920x1080), `Web` (`entry` plus `properties`), `Canvas` (`SourceCanvas`, with nothing more to say, in a `.deck`, and `Canvas` in a `.board`), `Image` (`file`, a JPEG at the panel's size) |
| `WidgetSize` | `size`, plus optional `min` and `max` (`Resize`) |
| `PackageId` | `{tld}.{entity}.{name}` in lowercase, such as `local.user.clock`: what a package calls itself. Unique within its type |
| `QualifiedId` | `{type}.{id}`, such as `widget.local.user.clock`: what Glassdeck keys packages by, and their file names |
| `check(ProbedVideo)` | Whether a video meets the background spec, as `VideoFormat` or `SpecMismatch` |

Scripts are found by file name: `keyboard.luau`, `options.luau`, `host.luau`, `bridge.luau`.

### Canvases

A canvas's `.deck` holds `canvas.slang` and its scripts. Its `.board` holds what they compile to, so the keyboard runs it without Slang:

- `details` (`Canvas`): `api`, `scale`, `frame_rate`, the `[Inputs]` fields (`InputField`, `InputKind`), `targets` (`RenderTarget`: name, scale, `TargetFormat`, feedback) and `passes` (`Pass`: the target it writes). At most `MAX_PASSES` and `MAX_TARGETS`, 4 each.
- `shader.essl`, one `pass{n}.essl` per pass (`pass_shader(n)`): GL shaders for ARM's driver (`ArmCode`).
- `murrine/` (`MurrineCode`), if it could be compiled: code for Murrine. `info.json` has its version (`MURRINE_VERSION`) and how many functions there are. Each has `{n}.json`, `{n}.vert.bin` and `{n}.frag.bin`, and `{n}.pilot.bin` if its JSON has a `pilot`, passes first. `MurrineCode::read` refuses another version, missing parts, or files over 1 MB. `Program::parse` in murrine checks the GPU. `glassdeck-gpu --driver murrine` reads it.
- `CanvasFiles::read`: what the keyboard renderer needs.

## Source folders

| Item | Role |
|---|---|
| `DeckSource` | `deck.json` (`DECK_SOURCE`), which must be `Deck::FORMAT` and for `DECK_API`. A folder can leave out `details` until it's packed, as they aren't known while a video converts |
| `new_deck_json` | A new package's `deck.json` |
| `pack_folder(folder, out, preview)` | Pack any folder: `deck.json` and the files its kind can have, unchanged. It leaves out blank scripts, links, any preview already there, and everything else, such as `video.json`. Canvases use `glassdeck_slang::pack` to be checked first |
| `Deck::unpack(folder)` | The opposite, into a new folder. It leaves out the preview, and refuses names that aren't plain files on Windows, such as `a:b` and `CON` |
| `Preview` | A JPEG or PNG for a `.deck`, which must be drawn from pixels so it has no hidden details |
| `read_script`, `is_blank_script` | A script from a source folder; a blank one (only whitespace and comments) is the same as a missing one |

**A `.deck` is its source folder, packed.** Importing one only checks and unpacks it, so nothing is lost. `deck.json` has:

| Field | |
|---|---|
| `format`, `api` | `deck 5`, and the canvas, widget and script API it's made for (1) |
| `id`, `title`, `version` | |
| `author`, `description`, `license` | Optional. `license` is a name, such as `MIT`, and `LICENSE` can have the full text |
| `type`, `details` | A widget's sizes, or a background's `content`: `canvas`, `video`, `image` or `web`, with its fields |
| `preview_at` | Optional: seconds into a canvas or video for the app's still |

Its JSON schema is `schemas/deck.schema.json`. Nothing in a `.deck` says what file or folder it was made from.

## Resources

`Resource` = `ResourceKind` (`Keyboard` or `Host`) + `ResourceName`. A name resolves only inside its package's `assets/<kind>/`. `literal_resources(script)` finds the names a script uses.
