# glassdeck-docs

The script API as data, for the API reference: every global, type, field and method in `crates/glassdeck-luau/types`, with its signature, its doc comment and the scripts that get it.

## API

- `Reference::read(dir)`: reads a folder laid out as `crates/glassdeck-luau/types` is. A type file that no script gets is an error.
- `Reference::undocumented()`: each item without a doc comment, as `file:line: path`.
- `parse(name, text)`: one type file as a `File`: its first comment, when a blank line follows it, and its `Item`s.
- `Item`: a `Name` (`Global`, `Type`, `Field` or `Method`; `path()` gives `system.gpu` or `Path:move`), a `Kind`, its doc comment (the `--` lines right above it) and its line.
- `Kind`: `Table { extends }` for a global or type written over several lines, whose fields are items of their own; `Function(signature)`, written `(params) -> result` without a method's `self`; `Value(type)` for anything else.
- `Script`: `Widget`, `Effect`, `Canvas`, `Host`, `Options` and `Bridge`, and `files()`, the type files each gets. glassdeck-slang checks those against what it loads.

The parser reads only the syntax the type files use (`declare`, `declare function`, `declare extern type`, `export type`, and tables written over lines) and refuses any other line, a field type spread over lines, and a comment that sits above nothing.

## Test

`every_item_has_a_doc_comment` fails, naming each item, when something in the type files has no comment above it.

## Platform

Portable, no dependencies beyond anyhow.
