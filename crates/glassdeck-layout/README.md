# glassdeck-layout

Where each key sits on the Flux keyboard's 1920x1080 panel, in panel pixels, for the ANSI and ISO layouts. The app uses it to draw the keyboard and snap widgets, and the keyboard uses it to place key labels and key effects.

Keys are numbered row by row, left to right, the same order the key scanner reports presses in. `Layout::key_at(x, y)` returns the key under a point.

The widget area is the band at the top of the panel, from its top edge down to 80 px above the F-row, where the band visibly divides from the keys. Widgets snap to it, but they can go anywhere on the panel.

The key positions come from Keyglass, under `LICENSE.keyglass`.
