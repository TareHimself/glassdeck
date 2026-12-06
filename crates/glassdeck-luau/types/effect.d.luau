-- A key effect's `keyboard.luau`.

-- A key. `index` counts from 1, left to right along each row, starting with the top row.
export type Key = { index: number, center: vector, size: vector, radius: number }

-- A rectangular area. `offset` is its top-left.
export type Area = { offset: vector, size: vector }

-- One key press, as `script.on_draw_press` passes it to its callback.
export type Press = {
    -- The key, with its place in the drawing area.
    key: Key,
    -- Where the drawing area is on the board, in the same pixels as `script.keys`.
    area: Area,
    -- Seconds since the key went down.
    age: number,
    -- Seconds since the key came up, or `nil` while it's held.
    released: number?,
    -- Stops drawing this press. Otherwise it stops when its Linger time runs out after the key comes up.
    done: () -> (),
}

-- Each press draws in its own area. With Draws set to Around the key, that's the key plus two keys of room on
-- every side, and with Whole board it's the whole board. (0, 0) is the area's top-left. Key effects draw at
-- half the screen's resolution, so sizes and positions here are in half-size pixels.
declare extern type Effect extends OptionsEvent with
    -- Calls `callback` to draw each press, every frame while it lasts. Every key effect has to call this.
    on_draw_press: (callback: (ui: Ui, press: Press) -> ()) -> ()
    -- Every key on the board. `script.keys[n].center - press.area.offset` places key `n` in the drawing
    -- area.
    keys: { Key }
    -- The files under Keyboard in the Resources tab. `script.resources.sparkle` is the sprite called sparkle.
    resources: KeyboardResources
end

-- `script` in a key effect's `keyboard.luau`. Each `on_` function can only be called once, and a second call
-- is an error.
declare script: Effect

-- Messages from `host.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- `host.bridge.<message>(value)` sends `host.luau` one of the messages in `bridge.luau`.
declare host: { bridge: MessagesSent }
