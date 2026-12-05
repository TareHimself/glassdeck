---
title: Options
sidebar:
  order: 4
---

`options.luau` declares the settings the app shows for a package. The pomodoro timer has two sliders:

<!-- sample content/widgets/pomodoro/options.luau -->

- [`option`](ref:option) takes a key, a label, and a field. Without a label, the key is used: `"drift_speed"` reads "Drift speed".
- The field says what kind of setting it is: [`field.range`](ref:field.range) is a slider, and [`step`](ref:RangeField:step) and [`unit`](ref:RangeField:unit) change how it moves and reads. The others are [`field.toggle`](ref:field.toggle), [`field.number`](ref:field.number), [`field.text`](ref:field.text), [`field.choice`](ref:field.choice) and [`field.color`](ref:field.color).
- [`section`](ref:section) groups options under a heading, and [`heading`](ref:heading) adds a heading on its own.

`options.luau` runs again whenever a value changes, with the values in `current`, so `:visible(...)` can hide an option that doesn't apply. Each run has to declare the same options, which is why it doesn't get `os` or `math.random`.

## Where the values go

The values go to one half only:

- **No `host.luau`:** they go to the keyboard's [`script.on_options`](ref:OptionsEvent.on_options), as the pomodoro's do.
- **With a `host.luau`:** they go to the host's [`script.on_options`](ref:host/script.on_options), which also says what changed. The host sends the keyboard what it needs over the bridge. The weather widget's host looks up the place you type, and sends the keyboard its weather.

The pomodoro's `keyboard.luau`:

<!-- sample content/widgets/pomodoro/keyboard.luau -->

`on_options` runs when the widget starts and after every change, so the script needs no other setup.

## Keeping state across a reload

When the package reloads, the script starts again. The pomodoro keeps its countdown: what [`script.on_unload`](ref:Widget.on_unload) returns is [`script.saved`](ref:Widget.saved) in the next run.
