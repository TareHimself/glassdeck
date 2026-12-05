---
title: Resources and sprites
sidebar:
  order: 5
---

Widgets and effects can use their own files, like icons, pictures, sprite sheets and data. You add them in the editor's Resources tab, with Add files or by dropping them in. Keyboard shows the files `keyboard.luau` can use, and Host shows the ones for `host.luau`. Each script finds its files in `script.resources`.

## Using a file

Folders become tables, and file names lose their extension, with dashes turned into underscores. The weather widget has `partly-cloudy.svg` in an `icons` folder under Keyboard, and its `keyboard.luau` reaches it like this.

```luau
script.resources.icons.partly_cloudy
```

[`ui:image`](ref:Ui:image) draws an SVG or a PNG. If you want a file's bytes instead, for a JSON table of codes for example, use [`Resource:read`](ref:Resource:read). Files under Host stay on your PC and never go to the keyboard.

## Sprites

A sprite is an animation. It's a `.sprite.json` file plus the sheets of frames next to it. The sparkle effect has one, in two files.

```text
sparkle.sprite.json
sparkle.sprite.1.png
```

<!-- sample content/effects/sparkle/assets/keyboard/sparkle.sprite.json -->

`cell` is the size of one frame in pixels, and `delay` is how many milliseconds each frame stays on screen. You don't have to write this by hand, because the Resources tab can turn a GIF into a sprite.

The effect draws one burst for each key press.

<!-- sample content/effects/sparkle/keyboard.luau -->

[`sprite.auto`](ref:sprite.auto) plays the animation on its own. You pass [`ui:sprite`](ref:Ui:sprite) how far into the animation you are as `time`, here the press's age, and it draws the right frame and redraws when the next one is due. If you'd rather pick each frame yourself, use [`sprite.manual`](ref:sprite.manual) and pass the frame you want as `frame`.

## Pictures made while it runs

Some pictures only exist while the widget runs, like the cover of the song that's playing. `host.luau` shrinks them and sends them to the keyboard by name. This line is from the now-playing widget's `host.luau`.

```luau
live.put("cover", image.fill(now.cover, COVER_SIDE, COVER_SIDE))
```

[`image.fill`](ref:image.fill) scales and crops the cover to a square, and [`live.put`](ref:live.put) sends it. In `keyboard.luau`, [`live.resource`](ref:keyboard/live) finds it by the same name.

```luau
local cover = live.resource("cover")
-- in script.on_draw:
ui:image(cover, { w = "100%", h = "100%", radius = 12 * s })
```

It draws nothing until the first picture arrives. [`live.clear`](ref:live.clear) removes the picture again.
