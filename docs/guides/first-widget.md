---
title: Your first widget
sidebar:
  order: 2
---

A clock that shows the time and the date, and shows seconds when you turn that option on. It's the `clock` sample in Glassdeck's repo, in `content/widgets/clock`.

<!-- package content/widgets/clock clock.png keyboard.luau -->

## The files

The clock has three files. `manifest.json` says it's a widget and how big it starts, `keyboard.luau` draws it, and `options.luau` adds the seconds switch. It doesn't need anything from your PC, so there's no `host.luau`.

## Drawing the time

Glassdeck calls [`script.on_draw`](ref:Widget.on_draw) whenever the widget needs drawing, and hands it a [`Ui`](ref:Ui) to draw with:

<!-- sample content/widgets/clock/keyboard.luau script.on_draw -->

[`ui:column`](ref:Ui:column) stacks whatever its function draws from top to bottom. The two lines of text share the widget's height three parts to one, because of `grow`, and `font_size = "fill"` makes each line as big as its share allows. The padding and the gap are worked out from [`ui.size`](ref:Ui.size), the widget's size in pixels, so the clock looks right at any size.

[`ui:row`](ref:Ui:row) and [`ui:stack`](ref:Ui:stack) work the same way, side by side and on top of each other. Everything else you can draw is on the [`Ui`](ref:Ui) page.

The date is drawn in `color.hex("#ffffffc0")`, which is white at three quarters. [`color`](ref:color) has other ways to make a colour, from numbers or from hue and saturation. `os.date` comes with Luau itself, and [Luau built-ins](page:reference/luau) lists the rest of what scripts can use.

## Redrawing every second

A widget only redraws when it starts, when it's resized, and when its script asks. A clock has to change every second, so it asks:

<!-- sample content/widgets/clock/keyboard.luau script.every -->

[`script.every`](ref:Widget.every) calls its function once a second, and [`script.redraw`](ref:Widget.redraw) runs `on_draw` again. For animation there's [`script.request_frame`](ref:Widget.request_frame), which runs once at the next screen refresh, and again every time you ask.

## The seconds option

`options.luau` declares one option, a switch that starts off:

<!-- sample content/widgets/clock/options.luau -->

The app shows it in the widget's options as "Show seconds". The clock has no `host.luau`, so the value comes straight to the keyboard script:

<!-- sample content/widgets/clock/keyboard.luau script.on_options -->

[`script.on_options`](ref:OptionsEvent.on_options) runs when the widget starts and again whenever someone changes an option. The clock keeps the value in `seconds`, a local at the top of the file, and redraws. [Options](page:guides/options) covers the other kinds of option.

## Trying it

In the app, open Widgets and choose New widget. Give it a title and a size, and press Create. The editor opens with a `keyboard.luau` that draws the title. Paste the clock's code over it, and the preview changes as you type. Fill in `options.luau` the same way, then press Save.

To put it on the keyboard, go to the Overview, add it with Add widget, move it where you want it, and press Apply to keyboard.
