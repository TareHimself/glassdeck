# glassdeck-widget

Runs widgets and script key effects from their `keyboard.luau`, each in its own Luau VM, and draws them. The keyboard and the desktop app's previews run the same code, so a preview matches the keyboard. The [docs site](https://tarehimself.github.io/glassdeck/) documents the drawing API.

On the keyboard every widget runs in one process, so drawing has limits of its own on top of a script's time and memory limits. A widget that goes over one, or crashes, stops on its own, and its error shows in its place on the screen.

Text uses the built-in Noto Sans JP Bold from `fonts/` (Latin, Cyrillic and Japanese), under the SIL Open Font License in `fonts/OFL.txt`. A package can bring its own font.

## Testing

```sh
cargo test -p glassdeck-widget
```

The tests start every example widget in `content/widgets/` and draw it. They need no GPU or native libraries.
