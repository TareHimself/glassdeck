# glassdeck-widget

Runs the keyboard half of widgets and script key effects, each one's `keyboard.luau` in its own Luau VM, drawing with the `ui` API. On the keyboard, glassdeck-receiver runs every placed widget and glassdeck-gpu runs script key effects. The desktop app runs the same code for its previews, so a preview matches the keyboard. The drawing API is documented on the [docs site](https://tarehimself.github.io/glassdeck/).

A draw comes out one of two ways. For the keyboard's GPU it's a scene of shapes, where only text lines and images become bitmaps, reused until they change. For the CPU it's a tile of premultiplied pixels, which the app's preview uses. A board built for the keyboard stores its pictures as ASTC, which only the GPU path can draw.

Text uses the built-in Noto Sans JP Bold from `fonts/` (Latin, Cyrillic and Japanese), under the SIL Open Font License in `fonts/OFL.txt`. A package can bring its own font.

## Limits

A script's 100 ms and 64 MB limits don't cover the Rust code it calls, and on the keyboard every widget runs in one process, so running out of memory or stack there would stop them all. Drawing has its own limits for that reason. Going over one stops only that widget, with the error drawn in its rectangle.

- `ui:box` nests up to 8 deep, with up to 32 levels of containers inside each.
- One draw can record about 8 MB, counted roughly as the memory it takes to lay out and draw.
- A text line or picture can have up to 8 panels' worth of pixels, and text can be up to 512 px.
- An SVG can be up to 256 KB. Embedded images, `<use>`, markers, patterns, filters and masks are errors, and an SVG can't open files.
- A widget holds up to 4 MB of live resources from its host half, and the least recently drawn go first.

A panic in one widget also stops only that widget.

## Testing

```sh
cargo test -p glassdeck-widget
```

The tests start every example widget in `content/widgets/` and draw it, and lay the bundled widgets out at different sizes. They need no GPU or native libraries.
