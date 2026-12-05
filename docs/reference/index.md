---
title: Scripts
sidebar:
  order: 0
---

Each kind of script, and the pages of what it can use. Luau's own library is on [Luau's library](page:reference/luau).

<!-- scripts -->

## Made for each package

Some types come from the package's own files, so they aren't on these pages:

| Type | Made from |
| --- | --- |
| `Options`, `Changed` | `options.luau`'s options |
| `MessagesHeard`, `MessagesSent` | `bridge.luau`'s messages: `bridge.on_<message>` hears one, and `.bridge.<message>(...)` sends one |
| `KeyboardResources`, `HostResources` | The files in `assets/keyboard/` and `assets/host/` |
| `inputs` | The shader's `[Inputs]`, in a canvas or a shader key effect |
