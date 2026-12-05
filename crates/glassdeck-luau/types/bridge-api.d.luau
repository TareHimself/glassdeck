-- `bridge.luau` has one line for each message `keyboard.luau` and `host.luau` send each other,
-- written as `export type name = Kind<shape>`. The name is the message's name. Plain `type` lines, without
-- `export`, name shapes to reuse. A message can carry numbers, booleans, strings, `Color`, `vector`,
-- lists `{ T }`, tables of those, and `?` for optional values.

-- A state sent to the keyboard. Only the latest value matters, so a newer one replaces one not yet sent.
export type KeyboardState<T> = T
-- An event sent to the keyboard. Every one arrives, in order, and none are dropped.
export type KeyboardEvent<T> = T
-- An event sent to the host. Every one arrives, in order, and none are dropped.
export type HostEvent<T> = T
-- A colour, as four numbers from 0 to 1.
export type Color = vector
