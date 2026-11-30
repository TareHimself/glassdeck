# glassdeck-package

The two package formats, for backgrounds (video, web, canvas or image) and widgets. Used on both sides.

| | `.deck` (`Deck`) | `.board` (`Board`) |
|---|---|---|
| For | Sharing and editing | The keyboard |
| A canvas's shaders | `canvas.slang` only | Compiled code only, for each GPU driver |
| Scripts | All four | `keyboard.luau` and `bridge.luau` |
| Resources | Both halves' | `assets/keyboard/` |
| Made by | `pack_folder`, `glassdeck_slang::pack` and glassdeck-convert | `Deck::write_board`, when a theme is applied or pushed |

**Nothing imports a `.board`, so its code always comes from this PC's compilers.** Each format has a list of what it can hold (`Format`), and a package with anything else doesn't open. So a `.deck` can't have compiled code. The manifest's `format` (`deck 5` or `board 1`) says which a file is, whatever its name.

Both are a ZIP of stored entries only, each aligned to 4 KB (`ALIGNMENT`), no ZIP64. Entries are read in place, never extracted.

## Types

| Type | Role |
|---|---|
| `Package<F>` | An open `Deck` or `Board`: `open(path)`, `built_in(bytes)` for one built into a program, `manifest`, `entry`, `read_entry`, `read_range`, and the scripts and resources by name. Only a `Deck` has `options_script` and `host_script`. `file_name`, `check_file_name` and `is_file` are for the format's file names |
| `Deck::write_board(out, compile)` | Writes the keyboard's `.board`. `compile` turns a `CanvasSource` into `CanvasCode`, and is only called for a canvas |
| `PackageWriter<F>` | `create(path, manifest)`, `add_bytes`, `add_file`, `finish` |
| `EntryReader` | `Read` over one entry |
| `Manifest` | `manifest.json`: `format` (`Deck::FORMAT` or `Board::FORMAT`), `id` (`PackageId`), `title`, `version`, `Origin`, optional `preview` (packed folders carry none: the app keeps stills itself), `network` (the hosts `host.luau` may reach, as `NetworkHost`), and `type` with its `details` (`Kind`) |
| `Kind` | `Background(Content)` or `Widget(WidgetSize)` |
| `Content` | `Video` (`file` and its `VideoFormat`: H.264 or HEVC at 1920x1080), `Web` (`entry` plus `properties`), `Canvas` (`SourceCanvas`, with nothing more to say, in a `.deck`, and `Canvas` in a `.board`), `Image` (`file`, a JPEG at the panel's size) |
| `WidgetSize` | `size`, plus optional `min` and `max` (`Resize`) |
| `PackageId` | `{tld}.{entity}.{name}` in lowercase, such as `local.user.clock`: what `deck.json` and `manifest.json` call the package. Unique within its type |
| `QualifiedId` | `{type}.{id}`, such as `widget.local.user.clock`: what Glassdeck keys packages by, and their file names |
| `Origin` | `WallpaperEngine`, `Converted`, or `Packed` (with a `source_digest` of what was packed) |
| `check(ProbedVideo)` | Whether a video meets the background spec, as `VideoFormat` or `SpecMismatch` |

Scripts are found by file name: `keyboard.luau`, `options.luau`, `host.luau`, `bridge.luau`.

### Canvases

A canvas's `.deck` holds `canvas.slang` and its scripts. Its `.board` holds what they compile to, so the keyboard runs it without Slang:

- `details` (`Canvas`): `api`, `scale`, `frame_rate`, the `[Inputs]` fields (`InputField`, `InputKind`), `targets` (`RenderTarget`: name, scale, `TargetFormat`, feedback) and `passes` (`Pass`: the target it writes). At most `MAX_PASSES` and `MAX_TARGETS`, 4 each.
- `shader.essl`, one `pass{n}.essl` per pass (`pass_shader(n)`): GL shaders for ARM's driver (`ArmCode`).
- `murrine/` (`MurrineCode`), if it could be compiled: code for Murrine. `info.json` has its version (`MURRINE_VERSION`) and how many functions there are. Each has `{n}.json`, `{n}.vert.bin` and `{n}.frag.bin`, and `{n}.pilot.bin` if its JSON has a `pilot`, passes first. `MurrineCode::read` refuses another version, missing parts, or files over 1 MB. `Program::parse` in murrine checks the GPU. `glassdeck-gpu --driver murrine` reads it.
- `CanvasFiles::read`: what the keyboard renderer needs.
- `canvas_sources` and `source_digest`: detect a stale built-in gradient.

## Source folders

| Item | Role |
|---|---|
| `DeckSource` | The hand-written `deck.json` (`DECK_SOURCE`): `id`, `title`, `version`, `type`, a widget's `details`, `preview_at` (seconds in, for the app's still) and `network` |
| `pack_folder` | Pack a widget folder |
| `read_script`, `is_blank_script` | A script from a source folder; a blank one (only whitespace and comments) is the same as a missing one |

`glassdeck pack` fills in the rest of the manifest, so a canvas's `deck.json` has no details. The JSON schema for `deck.json` is in `schemas/deck.schema.json`.

## Resources

`Resource` = `ResourceKind` (`Keyboard` or `Host`) + `ResourceName`. A name resolves only inside its package's `assets/<kind>/`. `literal_resources(script)` finds the names a script uses.
