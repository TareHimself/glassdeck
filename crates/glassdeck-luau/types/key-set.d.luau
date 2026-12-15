-- A key set's `keyboard.luau`. It runs on the keyboard and declares keys with `script.key`. Layers put
-- those keys on the keyboard; each key a layer shows gets its own `Key` and draws like a tiny widget.

-- One shown key: what it draws and what it does when pressed.
declare extern type Key with
    -- The key's size in pixels.
    size: vector
    -- Draws the key. The key's name is drawn small in its top-left corner, over what this draws.
    on_draw: (callback: (ui: Ui) -> ()) -> ()
    -- Calls `callback` with `true` when the key goes down and `false` when it comes up. A key that
    -- doesn't prevent the default action has already sent its own code by then.
    on_press: (callback: (down: boolean) -> ()) -> ()
    -- Runs `on_draw`'s callback again.
    redraw: () -> ()
    -- Calls `callback` once at the next screen refresh, then redraws. Ask again to keep animating.
    request_frame: (callback: (dt: number) -> ()) -> ()
end

-- What `script.key` declares: a title for the Key sets tab, whether the key replaces the slot's own
-- code, and `create`, which runs each time a layer shows the key, with that placement's options and
-- the key set's options in that layer. What `create` returns runs when the key stops being shown.
export type KeyDefinition = { title: string, prevents_default: boolean, create: (key: Key, options: { [string]: any }, set_options: { [string]: any }) -> (() -> ())? }

-- The `script` table of a key set.
declare extern type KeySet extends Keyboard with
    -- Declares a key, only while the script first runs.
    key: (id: string, definition: KeyDefinition) -> ()
    -- Presses and releases a key on the PC, by its QMK code, such as "KC_F13" or "KC_MEDIA_PLAY_PAUSE".
    send: (code: string) -> ()
    -- Holds a key down on the PC until `release`, or until the key set stops.
    hold: (code: string) -> ()
    -- Lets go of a key `hold` pressed.
    release: (code: string) -> ()
    -- The package's files for the keyboard, from the Resources tab, as tables.
    resources: KeyboardResources
end

-- This script, with its keys and its files.
declare script: KeySet
