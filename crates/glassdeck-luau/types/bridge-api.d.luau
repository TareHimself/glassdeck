-- bridge.luau: one line per message, `export type name = Kind<shape>`. The name is the message's;
-- local `type` lines name shapes to reuse. A message carries numbers, booleans, strings, Color, vector,
-- lists `{ T }`, tables of those, and `?` for optional.

-- To the keyboard. State: only the latest matters, so a newer value replaces one not yet sent.
export type KeyboardState<T> = T
-- To the keyboard. Event: every one arrives, in order, none dropped.
export type KeyboardEvent<T> = T
-- To the host. Event: every one arrives, in order, none dropped.
export type HostEvent<T> = T
-- A colour, as four numbers from 0 to 1
export type Color = vector
