# glassdeck-docs

Reads the Luau type files in `crates/glassdeck-luau/types` into a list of every global, type, field and method: its signature, the comment above it, and which scripts can use it. The docs site and the app editor's hover text are built from this.

## API

- `Reference::read(dir)`: reads a folder of type files. A file no script uses is an error.
- `Reference::undocumented()`: every item with no comment, as `file:line: path`.
- `parse(name, text)`: one type file, as a `File` with its opening comment and its `Item`s.
- `Item`: a `Name` (`Global`, `Type`, `Field` or `Method`; `path()` gives `system.gpu` or `Path:move`), a `Kind`, its comment and its line.
- `Kind`: `Table` when its fields are listed over several lines (each field is then its own item), `Function` with its signature, or `Value` for any other type.
- `luau_lsp_docs(definitions, files)`: the docs file the app gives luau-lsp, so hovering a built-in or picking it from completions shows its comment. Its keys look like `@glassdeck/global/system.gpu` and `@glassdeck/globaltype/Ui.rect`.
- `Script`: `Widget`, `Effect`, `ShaderEffect`, `Canvas`, `Host`, `Options` and `Bridge`, and `files()`, the type files each one gets. A glassdeck-slang test checks these match what it loads.

The parser only knows the syntax our type files use. Any other line is an error, as is a field type split over lines or a comment with nothing under it.

## Test

`every_item_has_a_doc_comment` fails when anything in the type files has no comment, and lists each one.

## Platform

Portable. Depends on anyhow, serde and serde_json.
