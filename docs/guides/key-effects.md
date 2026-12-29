---
title: Key effects
sidebar:
  order: 6
---

A key effect draws on the keyboard's screen each time you press a key. You can write one in Luau, with the same drawing calls a widget uses, or as a Slang shader.

## Making one

In the app, open Effects and choose New effect. Pick Script or Shader under Written as, give it a title, and press Create.

The editor has two settings under the preview. Draws is either Around the key or Whole board. Around the key gives each press the key you pressed plus two keys of room on every side, and Whole board lets it draw anywhere. Linger is how many seconds a press keeps drawing after you let go of the key, so it has time to fade out.

## In Luau

The hue-clock sample draws a ring that grows out of each key you press and fades after you let go. This is the part of its `keyboard.luau` that draws the ring.

<!-- sample content/effects/hue-clock/keyboard.luau script.on_draw_press -->

The function you pass to [`script.on_draw_press`](ref:ScriptEffect.on_draw_press) runs every frame, once for each press that's still drawing. It draws with the same [`Ui`](ref:Ui) a widget uses, and it's given a [`Press`](ref:Press). The press has the [`key`](ref:Press.key) you pressed, its [`age`](ref:Press.age) in seconds, and [`released`](ref:Press.released), the seconds since you let go. `released` is `nil` while the key is still down. Once the ring has faded, the code calls [`press.done()`](ref:Press.done) and that press stops drawing.

With Around the key, (0, 0) is the top-left corner of the press's area, and `key.center` is the middle of the pressed key inside it. If you need the other keys, [`script.keys`](ref:Keys.keys) has every key on the board, and [`script.on_key`](ref:Keys.on_key) hears each key go down and come up. A key's `id` says which key it is, and [`keyboard.keys`](ref:keyboard.keys) has the names to compare it with, as in `key.id == keyboard.keys.Space`.

## Colour from your PC

The ring's colour comes from your PC. The hue-clock's `host.luau` moves the hue on a little at a time and sends it to the keyboard. [Talking to the PC](page:guides/host) explains how sending works.

<!-- sample content/effects/hue-clock/host.luau -->

In `keyboard.luau`, the function passed to `bridge.on_hue` saves the newest hue, and every ring on screen uses it from its next frame.

## As a shader

The ripple sample is a shader effect. Its `effect.slang` runs once for every pixel near the press.

<!-- sample content/effects/ripple/effect.slang -->

A shader effect can have a `keyboard.luau` too, to set the shader's inputs. [Shader effect scripts](page:reference/shaders/effect) lists what that script can use.
