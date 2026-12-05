---
title: Key effects
sidebar:
  order: 6
---

A key effect draws something every time a key goes down: a ring, a splash, a burst of sparks. You can write one in Luau, with the same drawing calls as a widget, or as a Slang shader.

## The manifest

The `details` in an effect's manifest say how it draws:

<!-- sample content/effects/hue-clock/manifest.json -->

`program` is `"script"` for an effect written in Luau and `"shader"` for a Slang one. `area` is `"key"` to draw around the key that was pressed, or `"board"` to draw across the whole keyboard. `linger` is how many seconds a press keeps drawing after the key comes back up, which gives it time to fade out.

## In Luau

The hue-clock effect draws a ring that grows out of each key and fades once you let go:

<!-- sample content/effects/hue-clock/keyboard.luau script.on_draw_press -->

[`script.on_draw_press`](ref:Effect.on_draw_press) runs every frame for every press that's still going, with the same [`Ui`](ref:Ui) a widget gets. Each [`Press`](ref:Press) knows its [`key`](ref:Press.key), its [`age`](ref:Press.age) in seconds, and how long ago it was [`released`](ref:Press.released), which stays `nil` while the key is held. Once the ring has faded, [`press.done()`](ref:Press.done) stops drawing it.

A press draws in an area of its own: its key, with two keys of room on every side. (0, 0) is that area's top-left corner, and `key.center` is where the key sits inside it. If you need the other keys, [`script.keys`](ref:Effect.keys) has every one.

## Colour from the PC

The ring's colour comes from your PC. The effect's `host.luau` turns the hue a little at a time and sends it over the bridge, the same way the [cpu meter](page:guides/host) sends its readings:

<!-- sample content/effects/hue-clock/host.luau -->

On the keyboard, `bridge.on_hue` keeps the latest hue, and the next ring drawn uses it.

## As a shader

The ripple effect is a Slang shader, with `"program": "shader"` in its manifest. It runs once for every pixel near the press:

<!-- sample content/effects/ripple/effect.slang -->

A shader effect can have a `keyboard.luau` as well, to feed the shader's inputs while a key is held. What it can call is on the [shader scripts](page:reference/shaders/script) page.
