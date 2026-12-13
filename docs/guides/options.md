---
title: Options
sidebar:
  order: 4
---

Options are the settings people can change for your widget or effect in the app, like a colour or a city. You declare them in `options.luau`, and the app makes the controls. The `pomodoro` sample has two sliders, one for the work time and one for breaks.

<!-- package content/widgets/pomodoro pomodoro.png options.luau -->

## Declaring options

<!-- sample content/widgets/pomodoro/options.luau -->

[`option`](ref:option) takes a key, a label and a field. Your scripts read the value by its key, and the app shows the label. If you leave the label out, the app makes one from the key, so `drift_speed` shows as "Drift speed".

The field sets which control the app shows. [`field.range`](ref:field.range) is a slider between a lowest and a highest value. In the pomodoro, [`step`](ref:RangeField:step) makes the work slider move five minutes at a time, and [`unit`](ref:RangeField:unit) puts "min" after the number. The other fields are [`field.toggle`](ref:field.toggle) for a switch, [`field.number`](ref:field.number), [`field.text`](ref:field.text), [`field.choice`](ref:field.choice) for a list to pick from, and [`field.color`](ref:field.color).

If you have a lot of options, [`section`](ref:section) groups them under a heading, and [`heading`](ref:heading) adds a heading by itself.

## Options that depend on each other

`options.luau` runs again every time a value changes, with the values so far in `current`. You can use that to hide an option that doesn't apply, with [`:visible(...)`](ref:OptionHandle:visible). Each run has to declare the same options, and only `current` can change what they show, so `options.luau` can't use `os` or `math.random`.

## Where the values go

Both `keyboard.luau` and `host.luau` can hear the values, each with its own `script.on_options`. The function you pass runs when the widget starts and again after every change, with the values and which ones changed. A script that doesn't call `script.on_options` never sees them.

In `keyboard.luau` it's [`script.on_options`](ref:OptionsEvent.on_options). The pomodoro works this way.

<!-- sample content/widgets/pomodoro/keyboard.luau script.on_options -->

A work or break that's already running keeps its length, and new lengths apply from the next one.

In `host.luau` it's [`script.on_options`](ref:host/script.on_options), which runs on your PC. The weather widget uses that one. You type a place, `host.luau` looks up the weather there, and only the forecast goes to the keyboard.

## Secrets

Some services want an API token or a password. Declare one with [`secret`](ref:secret) instead of `option`.

```lua
option("city", "City", field.text("London"))
secret("token", "API token")
```

A secret has no default. The app shows it as Not set or Set, with a Replace button, and never shows the value once it's typed. A new value takes effect when you apply, like any other change. Glassdeck keeps it in Windows Credential Manager, not in the theme, so it isn't in theme files or exported packages. Secrets need Windows, and on other systems a package with one doesn't run.

Only your `host.luau` can read a secret. It arrives in `script.on_options` with the other options, so here it's `options.token`, and it's `nil` until someone sets it. `options.luau` and `keyboard.luau` can't read it, and changing only a secret doesn't run `keyboard.luau`'s `script.on_options`. That's why a package with a secret needs a `host.luau`. Without one, Glassdeck won't pack it or run it.

When an error or a `print` from `host.luau` contains the secret, Glassdeck shows `***` instead. Anything `host.luau` sends on purpose goes as it is, so send the token only to the service that needs it.

## Keeping state across a reload

When you update a widget, its scripts start again from the top. The pomodoro would lose its countdown, so it saves the timer before it stops.

<!-- sample content/widgets/pomodoro/keyboard.luau script.on_unload -->

Whatever the function passed to [`script.on_unload`](ref:Widget.on_unload) returns comes back as [`script.saved`](ref:Widget.saved) when the widget starts again after the update. After a fresh start, like when the keyboard restarts, `script.saved` is `nil`. The timer near the top of the file starts as `script.saved`, or as a new timer when nothing was saved.
