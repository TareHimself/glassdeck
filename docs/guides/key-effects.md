---
title: Key effects
sidebar:
  order: 6
---

A key effect draws each key press. Its manifest says how:

| `details` | What it means |
| --- | --- |
| `area` | `"key"` draws around the key pressed, `"board"` across the whole board. |
| `linger` | Seconds a press keeps drawing after the key comes up. |
| `program` | `"shader"` for a Slang shader; leave it out for `keyboard.luau`. |

## In Luau

The hue-clock draws a ring that grows out of each key and fades after it's released. Its `keyboard.luau`:

<!-- sample content/effects/hue-clock/keyboard.luau -->

- [`script.on_draw_press`](ref:Effect.on_draw_press) runs every frame for each press that's still going, with the same [`Ui`](ref:Ui) as a widget.
- A [`Press`](ref:Press) has its [`key`](ref:Press.key), its [`age`](ref:Press.age) in seconds, and [`released`](ref:Press.released) once the key is up. [`press.done()`](ref:Press.done) stops drawing it early.
- (0, 0) is the top-left of the press's drawing area: its key and two keys of room around it. [`script.keys`](ref:Effect.keys) has every key on the board.

Its `host.luau` turns the hue round the colour wheel, and sends it over the bridge, like the [cpu-meter](page:guides/host):

<!-- sample content/effects/hue-clock/host.luau -->

## As a shader

The ripple is a Slang shader, with `"program": "shader"` in its manifest. It runs for each pixel near the press:

<!-- sample content/effects/ripple/effect.slang -->

A shader effect can have a `keyboard.luau` too, to feed the shader's inputs while a key is pressed: see [Shader key effect keyboard.luau](page:reference/shader-effect).
