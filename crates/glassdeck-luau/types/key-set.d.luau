-- A key set's `keyboard.luau`. It runs on the keyboard. `config.luau` declares the set's keys, and this
-- script handles each as `script.keys.<id>`. Layers put the keys on the keyboard, and each placed key
-- draws like a tiny widget.

-- A placed key: the one that was pressed or is drawing. Each key's own type, such as `SceneKey`, adds
-- its `options`.
declare extern type Key with
    -- The key's size in pixels.
    size: vector
    -- Draws this key again.
    redraw: () -> ()
    -- Calls `callback` once at the next screen refresh, then redraws. Ask again to keep animating.
    request_frame: (callback: (dt: number) -> ()) -> ()
end

-- The `script` table of a key set, before its keys.
declare extern type KeySet extends Keyboard with
    -- Redraws every placed key of the set.
    redraw: () -> ()
    -- Presses and releases a key on the PC, by its QMK code, such as "KC_F13" or "KC_MEDIA_PLAY_PAUSE".
    send: (code: string) -> ()
    -- Holds a key down on the PC until `release`, or until the key set stops.
    hold: (code: string) -> ()
    -- Lets go of a key `hold` pressed.
    release: (code: string) -> ()
    -- The package's files for the keyboard, from the Resources tab, as tables.
    resources: KeyboardResources
end
