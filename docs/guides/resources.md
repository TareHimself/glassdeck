---
title: Resources and sprites
sidebar:
  order: 5
---

Widgets and effects can use their own files, like icons, pictures, sprites and data. You add them in the editor's Resources tab, with Add files or by dropping them in. The tab has two lists. Files under Keyboard are for `keyboard.luau`, and files under Host are for `host.luau` and stay on your PC.

## Using a file

Each script reads its files from `script.resources`. Folders become tables, and file names lose their extension, with dashes turned into underscores. So the weather widget's `icons/partly-cloudy.svg`, under Keyboard, is `script.resources.icons.partly_cloudy` in its `keyboard.luau`. When you select a file in the Resources tab, the app shows that line with a Copy button.

[`ui:image`](ref:Ui:image) draws an SVG or a PNG. If you want a file's bytes instead, for a JSON table of codes for example, use [`Resource:read`](ref:Resource:read).

## Sprites

A sprite is an animation made of frames. To make one, add a GIF and choose Sprite under Add it as, or select a sheet of frames and press Use as sprite. The sparkle effect has a sprite, and draws one burst of it for each key press.

<!-- sample content/effects/sparkle/keyboard.luau -->

With [`sprite.auto`](ref:sprite.auto), you pass [`ui:sprite`](ref:Ui:sprite) the seconds since the animation started as `time`, here the press's age, and it draws the frame for that moment. In a widget it also redraws when the next frame is due, so you don't need a timer. If you'd rather pick each frame yourself, use [`sprite.manual`](ref:sprite.manual) and pass the frame number as `frame`.

## Pictures from your PC

Some pictures come from your PC while the widget runs, like the cover of the song that's playing. The now-playing widget's `host.luau` sends the cover with this line.

```luau
live.put("cover", image.fill(now.cover, COVER_SIDE, COVER_SIDE))
```

[`image.fill`](ref:image.fill) scales and crops the cover to a square, and [`live.put`](ref:live.put) sends it to the keyboard as `"cover"`. In `keyboard.luau`, [`live.resource`](ref:keyboard/live) gets it by the same name.

```luau
local cover = live.resource("cover")
-- in script.on_draw
ui:image(cover, { w = "100%", h = "100%", radius = 12 })
```

`ui:image` draws nothing for it until the first picture arrives. [`live.clear`](ref:live.clear) removes the picture again.
