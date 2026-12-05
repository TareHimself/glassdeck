---
title: Talking to the PC
sidebar:
  order: 3
---

The keyboard can't read anything from your PC by itself, so it doesn't know how busy your CPU is. The `cpu-meter` sample shows how to get that information to it. Its `host.luau` reads the numbers on your PC and sends them to the keyboard, and its `keyboard.luau` draws them as two graphs.

<!-- package content/widgets/cpu-meter cpu-meter.png bridge.luau -->

## Declaring the message

Every message has to be declared in `bridge.luau`, one per line.

<!-- sample content/widgets/cpu-meter/bridge.luau -->

`usage` is the message's name, and both scripts use it. `{ cpu: number, memory: number }` is the data it carries. [`KeyboardState`](ref:KeyboardState) means it goes to the keyboard and only the newest one matters. If the keyboard falls behind, it skips the old readings and draws the newest. Use [`KeyboardEvent`](ref:KeyboardEvent) when every message has to arrive, and [`HostEvent`](ref:HostEvent) for messages from the keyboard to your PC.

## Sending from your PC

<!-- sample content/widgets/cpu-meter/host.luau -->

Once a second, `host.luau` reads [`system.cpu()`](ref:system.cpu) and [`system.memory()`](ref:system.memory) and sends both numbers with `keyboard.bridge.usage(...)`. That function exists because `bridge.luau` declares `usage`.

`host.luau` can do much more than read the system. [`media`](ref:media) controls what's playing, [`net`](ref:net) makes web requests, and [`store`](ref:store) keeps data between runs.

## Receiving it on the keyboard

<!-- sample content/widgets/cpu-meter/keyboard.luau bridge.on_usage -->

`bridge.on_usage` runs each time a `usage` message arrives. The widget adds both numbers to its history, keeps the last 60, and redraws. Most of the drawing is two calls to [`ui:graph`](ref:Ui:graph), one for each meter.

Sending from the keyboard to your PC works the same way. Declare a `HostEvent`, send it from `keyboard.luau` with `host.bridge.<name>(...)`, and receive it in `host.luau` with `bridge.on_<name>`.

## When the keyboard is unplugged

Messages sent while the keyboard is unplugged are lost, except for states. The newest value of each state arrives when the keyboard is plugged back in. If `host.luau` needs to know when the keyboard comes and goes, use [`script.on_keyboard`](ref:host/script.on_keyboard).
