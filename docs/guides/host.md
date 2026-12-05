---
title: Talking to the host
sidebar:
  order: 3
---

The keyboard can't see the PC. The cpu-meter sample reads the PC's CPU and memory use in `host.luau`, and sends them to `keyboard.luau`, which draws two graphs.

## 1. Declare the message

<!-- sample content/widgets/cpu-meter/bridge.luau -->

Each line of `bridge.luau` is one message: its name, and what it carries. The kind says how it travels:

| Kind | Goes to | When messages queue up |
| --- | --- | --- |
| [`KeyboardState`](ref:KeyboardState) | the keyboard | Only the latest is sent. |
| [`KeyboardEvent`](ref:KeyboardEvent) | the keyboard | Every one arrives, in order. |
| [`HostEvent`](ref:HostEvent) | the host | Every one arrives, in order. |

CPU use is a state: if the keyboard falls behind, only the newest reading matters.

## 2. Send it from the host

<!-- sample content/widgets/cpu-meter/host.luau -->

[`system.cpu()`](ref:system.cpu) and [`system.memory()`](ref:system.memory) read the PC. `keyboard.bridge.usage(...)` sends the message, named after the line in `bridge.luau`. [`host.luau`](page:reference/host) has the rest of what the host can do: the song playing, sound levels, web requests, and saved values.

## 3. Hear it on the keyboard

<!-- sample content/widgets/cpu-meter/keyboard.luau -->

`bridge.on_usage` hears the message. The keyboard keeps the last 60 readings and redraws with [`ui:graph`](ref:Ui:graph).

The other way works the same: declare a `HostEvent`, send it with `host.bridge.<name>(...)` from `keyboard.luau`, and hear it with `bridge.on_<name>` in `host.luau`.

## When the keyboard is away

When the keyboard is unplugged, messages sent meanwhile are dropped, except each state's latest, which arrives when it's back. [`script.on_keyboard`](ref:host/script.on_keyboard) tells `host.luau` when it comes and goes.
