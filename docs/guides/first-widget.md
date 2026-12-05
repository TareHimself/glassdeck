---
title: Your first widget
sidebar:
  order: 2
---

This guide builds a clock that shows the time and the date, and shows seconds when you turn that option on. It's the `clock` sample in Glassdeck's repo, in `content/widgets/clock`.

<!-- package content/widgets/clock clock.png keyboard.luau -->

## The scripts

The clock has two scripts. `keyboard.luau` draws it, and `options.luau` adds the switch for seconds. It doesn't need anything from your PC, so it has no `host.luau`.

## Drawing the time

Glassdeck calls [`script.on_draw`](ref:Widget.on_draw) whenever the widget needs drawing, and passes it a [`Ui`](ref:Ui) to draw with.

<!-- sample content/widgets/clock/keyboard.luau script.on_draw -->

[`ui:column`](ref:Ui:column) stacks what its function draws from top to bottom. `grow` splits the widget's height between the two lines, three parts for the time and one for the date, and `font_size = "fill"` makes each line as big as its part allows. The padding and the gap are worked out from [`ui.size`](ref:Ui.size), the widget's size in pixels, so the clock looks right at any size.

[`ui:row`](ref:Ui:row) lines things up side by side instead, and [`ui:stack`](ref:Ui:stack) puts them on top of each other. Everything else you can draw is on the [`Ui`](ref:Ui) page.

The date is drawn in `color.hex("#ffffffc0")`, which is white at three-quarters opacity. [`color`](ref:color) can also make a colour from numbers, or from a hue and a saturation. `os.date` is part of Luau, and [Luau built-ins](page:reference/luau) lists the rest of Luau's library you can use.

## Redrawing every second

A widget only redraws when it starts, when it's resized, and when its script asks it to. The clock has to change every second, so it asks once a second.

<!-- sample content/widgets/clock/keyboard.luau script.every -->

[`script.every`](ref:Widget.every) calls its function every second, and [`script.redraw`](ref:Widget.redraw) runs `on_draw` again. For animation, use [`script.request_frame`](ref:Widget.request_frame) instead. It draws once at the next screen refresh, and you call it again for each frame you want.

## The seconds option

`options.luau` declares one option, a switch that starts off.

<!-- sample content/widgets/clock/options.luau -->

The app shows it in the widget's options as "Show seconds". The clock has no `host.luau`, so the value goes straight to `keyboard.luau`.

<!-- sample content/widgets/clock/keyboard.luau script.on_options -->

[`script.on_options`](ref:OptionsEvent.on_options) runs when the widget starts, and again each time someone changes an option. The clock keeps the value in `seconds`, a local variable at the top of the file, and redraws. [Options](page:guides/options) covers the other kinds of option.

## Trying it

In the app, open Widgets and choose New widget. Give it a title and a size, then press Create. The editor opens with a `keyboard.luau` that draws the title. Paste the clock's code over it, and the preview updates as you type. Do the same in the `options.luau` tab, then press Save.

To put the clock on the keyboard, open the Overview, add it with Add widget, move it where you want it, and press Apply to keyboard.
