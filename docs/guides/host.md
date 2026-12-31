---
title: Talking to the PC
sidebar:
  order: 3
---

In the `cpu-meter` sample, `host.luau` reads how busy your PC's CPU and memory are and sends the numbers to the keyboard, where `keyboard.luau` draws them as two graphs.

<!-- package content/widgets/cpu-meter cpu-meter.png bridge.luau -->

## Declaring the message

Every message has to be declared in `bridge.luau`, one per line.

<!-- sample content/widgets/cpu-meter/bridge.luau -->

`usage` is the message's name, and both scripts use it. `{ cpu: number, memory: number }` is the data it carries. [`KeyboardState`](ref:KeyboardState) means it goes to the keyboard and only the newest one matters. If the keyboard falls behind, it skips the old readings and draws the newest. Use [`KeyboardEvent`](ref:KeyboardEvent) when every message has to arrive, and [`HostEvent`](ref:HostEvent) for messages from a widget to your PC.

## Sending from your PC

<!-- sample content/widgets/cpu-meter/host.luau -->

Once a second, `host.luau` reads [`system.cpu()`](ref:system.cpu) and [`system.memory()`](ref:system.memory) and sends both numbers with `keyboard.bridge.usage(...)`. That function exists because `bridge.luau` declares `usage`.

Besides [`system`](ref:system), `host.luau` can use [`media`](ref:media) to control what's playing, [`net`](ref:net) for web requests and [`store`](ref:store) to keep data between runs.

## Receiving it on the keyboard

<!-- sample content/widgets/cpu-meter/keyboard.luau bridge.on_usage -->

The function passed to `bridge.on_usage` runs each time a `usage` message arrives. The widget adds both numbers to its history, keeps the last 60, and redraws. Most of the drawing is two calls to [`ui:graph`](ref:Ui:graph), one for each meter.

A widget can send to your PC the same way. Declare a `HostEvent`, send it from the widget's `keyboard.luau` with `host.bridge.<name>(...)`, and receive it in `host.luau` with `bridge.on_<name>`. Key effects, backgrounds, controllers and layers can't send anything to your PC, because they hear your key presses and those stay on the keyboard.

## When the keyboard is unplugged

Messages sent while the keyboard is unplugged are lost, except for states. The newest value of each state arrives when the keyboard is plugged back in. To run code in `host.luau` when the keyboard is unplugged or plugged back in, use [`script.on_keyboard`](ref:host/script.on_keyboard).
