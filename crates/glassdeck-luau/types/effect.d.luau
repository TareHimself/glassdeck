-- keyboard.luau in a key effect: runs on the keyboard and draws each key press, with the same ui as a
-- widget (drawing.d.luau). script.on.draw_press(function(ui, press) ... end) runs every frame for each
-- press that's still going, and the script keeps its state in its own locals.
-- A press draws in its drawing area: its key and two keys of room on every side, or the whole board if
-- the effect draws on the whole board. (0, 0) is the area's top-left. The effect layer has half the
-- panel's pixels, and so do ui, press and script.keys.

-- A key; index counts from 1, in the keyboard layout's order: row by row, left to right
export type Key = { index: number, x: number, y: number, w: number, h: number, radius: number }

export type Area = { x: number, y: number, w: number, h: number }

export type Press = {
    -- The key, where it is in the drawing area
    key: Key,
    -- Where the drawing area is on the board, in the pixels of script.keys
    area: Area,
    -- Seconds since the key went down
    age: number,
    -- Seconds since the key came up; nil while it's held
    released: number?,
    -- Stops drawing this press; it also stops on its own once it has lingered after the key came up
    done: () -> (),
}

-- Each callback is registered once; a second call is an error.
export type Effect = {
    on: OptionsEvent & {
        -- Draws one press, each frame while it lasts; required
        draw_press: (callback: (ui: Ui, press: Press) -> ()) -> (),
    },
    -- Every key on the board: script.keys[n].x - press.area.x places key n in the drawing area
    keys: { Key },
    -- assets/keyboard/ as tables: script.resources.sparkle is sparkle.png (see resources.d.luau)
    resources: KeyboardResources,
    -- a file in assets/keyboard/ by a path built while running
    resource: (name: string) -> Resource,
}

-- This script: its callbacks, the keys and its files
declare script: Effect

-- Messages from the host half (bridge.luau): bridge.on.<message>(callback)
declare bridge: { on: MessagesHeard }

-- The host half: host.bridge.<message>(value) sends it one (bridge.luau)
declare host: { bridge: MessagesSent }
