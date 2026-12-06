-- A script key effect's `keyboard.luau`. It runs on the keyboard and draws each key press, with the same
-- `Ui` as a widget. The function you give `script.on_draw_press(function(ui, press) ... end)` runs every
-- frame for each press that's still going, and the script keeps its state in its own locals.
-- A press draws in its drawing area: its key and two keys of room on every side, or the whole board if
-- the effect draws on the whole board. (0, 0) is the area's top-left. `ui`, `press` and `script.keys`
-- are all in panel pixels.

-- A rectangular area. `offset` is its top-left.
export type Area = { offset: vector, size: vector }

-- One key press, as `script.on_draw_press`'s callback gets it.
export type Press = {
    -- The key, with its place in the drawing area.
    key: Key,
    -- Where the drawing area is on the board, in the same pixels as `script.keys`.
    area: Area,
    -- Seconds since the key went down.
    age: number,
    -- Seconds since the key came up, or `nil` while it's held.
    released: number?,
    -- Stops drawing this press. It also stops on its own once it has lingered after the key came up.
    done: () -> (),
}

-- The `script` table of a script key effect. Register each callback once: a second call is an error.
declare extern type ScriptEffect extends Keys with
    -- Draws one press, each frame while it lasts. Every script key effect must register one.
    on_draw_press: (callback: (ui: Ui, press: Press) -> ()) -> ()
    -- The package's files for the keyboard, from the Resources tab, as tables. `script.resources.sparkle`
    -- is `sparkle.sprite.json`.
    resources: KeyboardResources
end

-- This script, with its callbacks, the keys and its files.
declare script: ScriptEffect
