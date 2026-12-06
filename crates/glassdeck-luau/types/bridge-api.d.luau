-- Each line of `bridge.luau` declares a message that `keyboard.luau` and `host.luau` send each other, as
-- `export type name = Kind<data>`. A line without `export` names a table shape to reuse in messages. Messages
-- can carry numbers, booleans, strings, `Color`, `vector`, lists like `{ number }`, and tables of those. Put
-- `?` after a type to make it optional.

-- A message to the keyboard where only the newest value matters. A newer one replaces one that hasn't been
-- sent yet, and the newest one is sent again when the keyboard is plugged back in.
export type KeyboardState<T> = T
-- A message to the keyboard that's never skipped. They arrive in order, but ones sent while the keyboard is
-- unplugged are lost.
export type KeyboardEvent<T> = T
-- A message from a widget's `keyboard.luau` to `host.luau`. They arrive in order. Key effects and backgrounds
-- can't send any, because the key presses they hear stay on the keyboard.
export type HostEvent<T> = T
-- A colour, as four numbers from 0 to 1.
export type Color = vector
