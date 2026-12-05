---
title: Talking to the PC
sidebar:
  order: 3
---

The keyboard can't see your PC, so on its own it has no idea how busy the CPU is. The `cpu-meter` sample gets that across: its `host.luau` reads the numbers on the PC and sends them over, and its `keyboard.luau` draws them as two graphs.

<!-- package content/widgets/cpu-meter cpu-meter.png bridge.luau -->

## Declaring the message

Every message a package sends is declared in `bridge.luau`, one per line:

<!-- sample content/widgets/cpu-meter/bridge.luau -->

`usage` is the message's name, and both halves use it. `{ cpu: number, memory: number }` is what it carries. [`KeyboardState`](ref:KeyboardState) says it goes to the keyboard and only the newest one matters, so if the keyboard falls behind, it skips the old readings. That's what you want for a meter. When every message has to arrive, use [`KeyboardEvent`](ref:KeyboardEvent) instead, or [`HostEvent`](ref:HostEvent) for messages from the keyboard to the PC.

## Sending from the PC

<!-- sample content/widgets/cpu-meter/host.luau -->

Once a second, `host.luau` reads [`system.cpu()`](ref:system.cpu) and [`system.memory()`](ref:system.memory) and sends both with `keyboard.bridge.usage(...)`. That function is there because `bridge.luau` declared `usage`.

The PC half can do a lot more than read the system. There's [`media`](ref:media) for what's playing, [`net`](ref:net) for web requests, and [`store`](ref:store) for keeping things between runs.

## Hearing it on the keyboard

<!-- sample content/widgets/cpu-meter/keyboard.luau bridge.on_usage -->

`bridge.on_usage` runs each time a `usage` message arrives. The widget adds both numbers to its history, keeps the last 60, and redraws. The drawing is mostly [`ui:graph`](ref:Ui:graph), once for each meter.

Sending the other way works the same. Declare a `HostEvent`, send it from `keyboard.luau` with `host.bridge.<name>(...)`, and hear it in `host.luau` with `bridge.on_<name>`.

## When the keyboard is unplugged

Messages sent while the keyboard is away are dropped, except the newest value of each state, which arrives when it's back. If `host.luau` needs to know, [`script.on_keyboard`](ref:host/script.on_keyboard) tells it when the keyboard comes and goes.
