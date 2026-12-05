---
title: Files and sprites
sidebar:
  order: 5
---

## Files in the package

Files in `assets/keyboard/` are `script.resources` in `keyboard.luau`, and files in `assets/host/` are `script.resources` in `host.luau`. Folders become tables, and names lose their extension, with `-` turned into `_`. The weather widget's `assets/keyboard/icons/partly-cloudy.svg` is:

```luau
script.resources.icons.partly_cloudy
```

[`ui:image`](ref:Ui:image) draws an `.svg` or a `.png`, and [`Resource:read`](ref:Resource:read) gives any file's bytes.

## Sprites

A sprite is an animation: a `.sprite.json` beside the sheets of frames it describes. The sparkle effect's files:

```text
assets/keyboard/sparkle.sprite.json
assets/keyboard/sparkle.sprite.1.png
```

<!-- sample content/effects/sparkle/assets/keyboard/sparkle.sprite.json -->

`cell` is one frame's size in pixels, and `delay` is how long each frame shows, in milliseconds. The sparkle draws one burst per key press:

<!-- sample content/effects/sparkle/keyboard.luau -->

- [`sprite.auto`](ref:sprite.auto) plays by itself: [`ui:sprite`](ref:Ui:sprite) picks the frame from `time`, and redraws when that frame ends.
- [`sprite.manual`](ref:sprite.manual) shows the frame you pick with `frame`.

## Pictures sent while it runs

Some pictures only exist at run time, like the cover of the song playing. `host.luau` makes it small with [`image.fill`](ref:image.fill) or [`image.fit`](ref:image.fit), and sends it with [`live.put`](ref:live.put). The keyboard draws it by name. From the now-playing widget, on the host:

```luau
live.put("cover", image.fill(now.cover, COVER_SIDE, COVER_SIDE))
```

and on the keyboard:

```luau
local cover = live.resource("cover")
-- in script.on_draw:
ui:image(cover, { w = "100%", h = "100%", radius = 12 * s })
```

A live picture draws nothing until it arrives, and [`live.clear`](ref:live.clear) takes it away again.
