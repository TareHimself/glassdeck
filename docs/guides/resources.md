---
title: Resources and sprites
sidebar:
  order: 5
---

Packages can bring their own files: icons, pictures, sprite sheets, data. Put them in `assets/keyboard/` for the keyboard half or `assets/host/` for the PC half, and each script finds its own in `script.resources`.

## Files in the package

Folders turn into tables, and names lose their extension, with dashes turned into underscores. The weather widget's `assets/keyboard/icons/partly-cloudy.svg` is:

```luau
script.resources.icons.partly_cloudy
```

[`ui:image`](ref:Ui:image) draws an SVG or a PNG. If you want a file's bytes instead, say a JSON table of codes, [`Resource:read`](ref:Resource:read) gives you them. Files in `assets/host/` stay on your PC and never go to the keyboard.

## Sprites

A sprite is an animation: a `.sprite.json` file and the sheets of frames next to it. The sparkle effect has one:

```text
assets/keyboard/sparkle.sprite.json
assets/keyboard/sparkle.sprite.1.png
```

<!-- sample content/effects/sparkle/assets/keyboard/sparkle.sprite.json -->

`cell` is the size of one frame in pixels, and `delay` is how many milliseconds each frame stays up. The editor's Resources tab can turn a GIF into one for you.

The effect draws one burst for each key press:

<!-- sample content/effects/sparkle/keyboard.luau -->

[`sprite.auto`](ref:sprite.auto) plays the animation by itself. You tell [`ui:sprite`](ref:Ui:sprite) how far in it is with `time`, here the press's age, and it picks the right frame and redraws when the next one is due. If you'd rather choose each frame yourself, [`sprite.manual`](ref:sprite.manual) shows whichever one you pass as `frame`.

## Pictures made while it runs

Some pictures don't exist until the package runs, like the cover of the song that's playing. The PC half shrinks those and sends them to the keyboard by name. From the now-playing widget's `host.luau`:

```luau
live.put("cover", image.fill(now.cover, COVER_SIDE, COVER_SIDE))
```

[`image.fill`](ref:image.fill) scales and crops the cover to a square, and [`live.put`](ref:live.put) sends it. On the keyboard, [`live.resource`](ref:keyboard/live) finds it by the same name:

```luau
local cover = live.resource("cover")
-- in script.on_draw:
ui:image(cover, { w = "100%", h = "100%", radius = 12 * s })
```

It draws nothing until the first picture arrives, and [`live.clear`](ref:live.clear) takes it away again.
