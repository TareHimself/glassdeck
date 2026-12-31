---
title: Key layers
sidebar:
  order: 7
---

A layer puts things on your keyboard's keys. The keys it leaves empty show the layer below it. This guide makes a layer for a game: its flight keys only show while you fly, and the labels on some other keys come from the PC.

## Sub-layers

A layer has one or more sub-layers, and each has its own keys. When two that are on have the same key, the higher one in the list shows.

In the app, open Key layers, choose a layer and press Edit. Add sub-layer asks for a name and one of two types:

- A fixed sub-layer has the keys you put on it in the editor.
- A dynamic one is empty until the layer's script fills it.

On by default decides which sub-layers show when the layer turns on. A layer without a script shows those and nothing else.

The layer in this guide has three, from the top:

| Sub-layer | Type | On by default | What's on it |
| --- | --- | --- | --- |
| `flight` | Fixed | No | The keys for flying |
| `binds` | Dynamic | Yes | What the script puts there |
| `main` | Fixed | Yes | The keys you always want |

## The script

A layer can have the same four scripts as a widget. They run while the layer is on, and start from the top each time it turns on. Nothing they had is kept, except what `host.luau` put in [`store`](ref:store).

`bridge.luau` declares the two messages that the PC sends.

<!-- sample apps/desktop/src-tauri/src/mcp/layer_example/bridge.luau -->

`host.luau` runs on your PC. It sends which keys do what, and whether the game is in front. A real one could ask the game itself, with [`net`](ref:net).

<!-- sample apps/desktop/src-tauri/src/mcp/layer_example/host.luau -->

`keyboard.luau` runs on the keyboard. [`sublayers`](ref:SubLayer) has each sub-layer by its name.

<!-- sample apps/desktop/src-tauri/src/mcp/layer_example/keyboard.luau -->

[`set_active`](ref:SubLayer:set_active) turns a sub-layer on or off. [`set_keys`](ref:DynamicSubLayer:set_keys) replaces everything on a dynamic one, so a key that isn't in the new list becomes empty.

What `set_keys` puts on a key is an action that the layer declares in its own `config.luau`. The script draws it with `script.actions.<id>`, as in a key set.

<!-- sample apps/desktop/src-tauri/src/mcp/layer_example/config.luau -->

`label` only shows a text, so the key still types what it always does. Set `prevents_default` to `true` for a key that should only do what your script says.

## When a script fails

If `keyboard.luau` or `host.luau` stops with an error, the layer turns off and its keys go back to what's below. The Key layers tab says which layer stopped and why. It stays off until you change the layer and apply it, take it off, or restart the keyboard. A web request that fails isn't an error: `net.get` answers with what went wrong.

To clean up when the layer turns off, use [`script.on_unload`](ref:Layer.on_unload). Keys that the script holds on your PC are let go by themselves.
