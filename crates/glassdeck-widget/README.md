# glassdeck-widget

Runs the keyboard half of widgets and script key effects. Each one's `keyboard.luau` gets its own Luau VM and draws with the `ui` API. The keyboard and the desktop app's previews run the same code, so a preview matches the keyboard. The [docs site](https://tarehimself.github.io/glassdeck/) documents the drawing API.

On the keyboard every widget runs in one process, so drawing has limits of its own on top of a script's time and memory limits. Going over one, or a panic, stops only that widget, and its error is drawn in its rectangle.

Text uses the built-in Noto Sans JP Bold from `fonts/` (Latin, Cyrillic and Japanese), under the SIL Open Font License in `fonts/OFL.txt`. A package can bring its own font.

## Testing

```sh
cargo test -p glassdeck-widget
```

The tests start every example widget in `content/widgets/` and draw it. They need no GPU or native libraries.
