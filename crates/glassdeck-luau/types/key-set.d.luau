-- A key set's `keyboard.luau`. It runs on the keyboard. `config.luau` declares the set's actions, and this
-- script handles each as `script.actions.<id>`. Layers put the actions on the keyboard, and each key with
-- one draws like a tiny widget. A layer's `keyboard.luau` handles the layer's own actions the same way.

-- The keyboard key an action is on: the one that was pressed or is drawing. Each action has a type of its
-- own, such as `SceneKey`, which adds its `options`.
declare extern type Key with
    -- The key's id, such as "F7". It's the same with Fn or Shift held.
    id: SendKey
    -- What the keyboard calls the key right now: "F7", or "Prev" while Fn is held. The key draws again
    -- when it changes.
    label: string
    -- The key's size in pixels.
    size: vector
    -- Draws this key again.
    redraw: () -> ()
    -- Calls `callback` once at the next screen refresh, then redraws. Ask again to keep animating.
    request_frame: (callback: (dt: number) -> ()) -> ()
end

-- The keyboard this script runs on.
declare keyboard: {
    -- Every key's id by its name: `keyboard.keys.F7` is the text "F7". A misspelt name is an error.
    keys: KeyIds,
    -- Presses and releases a key on the PC, as in `keyboard.send(keyboard.keys.PlayPause)`.
    -- `keyboard.send(key.id)` sends what's printed on the key. Fn can't be sent.
    send: (key: SendKey) -> (),
    -- Holds a key down on the PC until `release`, or until the script stops.
    hold: (key: SendKey) -> (),
    -- Lets go of a key `hold` pressed.
    release: (key: SendKey) -> (),
}

-- The `script` table of a key set or a layer, before its actions.
declare extern type KeySet extends Keyboard with
    -- Redraws every key with one of this package's actions.
    redraw: () -> ()
    -- The package's files for the keyboard, from the Resources tab, as tables.
    resources: KeyboardResources
end
