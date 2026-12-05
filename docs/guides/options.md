---
title: Options
sidebar:
  order: 4
---

Options are the settings people change for your package in the app, like a colour, a city or how long a timer runs. You declare them in `options.luau`, and the app makes the controls. The `pomodoro` sample has two sliders, one for work and one for breaks.

<!-- package content/widgets/pomodoro pomodoro.png options.luau -->

## Declaring options

<!-- sample content/widgets/pomodoro/options.luau -->

[`option`](ref:option) takes a key, a label and a field. Your scripts read the value by its key, and the app shows the label. You can leave the label out and the app makes one from the key, so `drift_speed` shows as "Drift speed".

The field decides the control. [`field.range`](ref:field.range) is a slider between a lowest and a highest value. Here [`step`](ref:RangeField:step) makes the work slider move five minutes at a time, and [`unit`](ref:RangeField:unit) puts "min" after the number. There's also [`field.toggle`](ref:field.toggle) for a switch, [`field.number`](ref:field.number), [`field.text`](ref:field.text), [`field.choice`](ref:field.choice) for a list, and [`field.color`](ref:field.color).

With a lot of options, [`section`](ref:section) groups them under a heading, and [`heading`](ref:heading) adds a heading on its own.

## Options that depend on each other

`options.luau` runs again every time a value changes, with the values so far in `current`. That lets you hide an option that doesn't apply right now, with [`:visible(...)`](ref:OptionHandle:visible). Because it runs so often, it has to declare the same options every time, which is why it can't use `os` or `math.random`.

## Where the values go

If the package has no `host.luau`, the values go straight to the keyboard, to [`script.on_options`](ref:OptionsEvent.on_options). That's what the pomodoro does:

<!-- sample content/widgets/pomodoro/keyboard.luau script.on_options -->

It runs when the widget starts and again after every change, so the timer picks up new lengths without any other setup.

With a `host.luau`, the values go to your PC instead, to the host's [`script.on_options`](ref:host/script.on_options), which also tells you what changed. The host then sends the keyboard what it needs over the bridge. The weather widget works like that: you type a place, the host looks up its weather, and only the forecast goes to the keyboard.

## Keeping state across a reload

When a package is updated, its scripts start again from the top. The pomodoro doesn't want to lose its countdown every time, so it hands the timer over:

<!-- sample content/widgets/pomodoro/keyboard.luau script.on_unload -->

Whatever [`script.on_unload`](ref:Widget.on_unload) returns comes back as [`script.saved`](ref:Widget.saved) in the next run. That's why the timer near the top of the file starts as `script.saved or` a fresh one.
