---
title: Your first widget
sidebar:
  order: 2
---

The clock sample shows the time and the date, with one option: show seconds. Its `keyboard.luau`:

<!-- sample content/widgets/clock/keyboard.luau -->

## Drawing

[`script`](ref:widget/script) is the widget. You register callbacks on it, once each.

- [`script.on_draw`](ref:Widget.on_draw) draws the widget, with a [`Ui`](ref:Ui).
- It runs when the widget starts, after it's resized, and when the script asks with [`script.redraw()`](ref:Widget.redraw). Nothing else redraws a widget, so the clock asks once a second, from a timer made by [`script.every`](ref:Widget.every).
- For animation, [`script.request_frame`](ref:Widget.request_frame) runs once at the next screen refresh, and again each time you ask.

## Layout

[`ui:column`](ref:Ui:column) lays out what its function draws, top to bottom. The two lines of text share the height 3 to 1 with `grow`, and `font_size = "fill"` makes each as big as fits. [`ui.size`](ref:Ui.size) is the widget's size in pixels, so the padding and gap grow with the widget.

[`ui:row`](ref:Ui:row) and [`ui:stack`](ref:Ui:stack) work the same way, left to right and layered. Without a layout, `offset` and `pivot` place things by hand, as in [`ui:text`](ref:Ui:text)'s options. Every drawing call is on the [Drawing](page:reference/drawing) page.

## Colours

Colours are [`Color`](ref:color/Color) values. [`color.hex("#ffffffc0")`](ref:color.hex) is white at 75%; [`color.rgb`](ref:color.rgb) and [`color.hsv`](ref:color.hsv) make them from numbers.

## Luau's own library

`os.date` comes with Luau. [Luau's library](page:reference/luau) lists what scripts keep: `string`, `math`, `table`, `os.date` and the rest.

## The option

<!-- sample content/widgets/clock/options.luau -->

[`option`](ref:option) declares a setting, and [`field.toggle`](ref:field.toggle) makes it a switch. The clock has no `host.luau`, so the values come straight to [`script.on_options`](ref:OptionsEvent.on_options) on the keyboard. [Options](page:guides/options) has the rest.
