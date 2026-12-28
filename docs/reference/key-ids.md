---
title: Key ids
---

Every key has an id, which is the name printed on it written as one word, such as `F7`, `PageUp` or `LeftShift`. The id names the key itself, so it stays the same while Fn or Shift is held. A key layer's file uses these ids to say which key something goes on.

In `keyboard.luau`, [`keyboard.keys`](ref:keyboard.keys) has them all, as in `keyboard.keys.F7`. The editor suggests them as you type and marks a misspelt one. The `id` of a key your script is given is one of these too.

A key set can also send a key to your PC, with [`keyboard.send(keyboard.keys.PlayPause)`](ref:keyboard.send). Some ids are only for that, because the keyboard has no key of its own for them.

<!-- keys -->

`LeftFn` and `RightFn` can't be sent, because the keyboard handles Fn itself. The keys each kind of keyboard has differ a little: `IsoBackslash` is only on ISO keyboards, for example, and `Insert` is only on ANSI ones.
