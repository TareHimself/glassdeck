# glassdeck-layout

Where every key and the widget area sit on the Flux keyboard's 1920x1080 panel, in panel pixels. Used on both sides.

Geometry adapted from Keyglass (see `LICENSE.keyglass`).

## API

- `PANEL_WIDTH`, `PANEL_HEIGHT`
- `Variant`: `Ansi` or `Iso`.
- `Layout::new(variant)`:
  - `keys: Vec<Rect>`, indexed like the firmware's pressed-key bitmap (row by row, left to right).
  - `widget_area: Rect`, the band above the F-row that widgets snap to; they can go anywhere on the panel.
  - `key_at(x, y)`: the key under a panel point.
- `Rect`: `x`, `y`, `width`, `height`, `centre()`.

## Platform

Portable, no dependencies.
