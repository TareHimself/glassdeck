-- The keys, for the `keyboard.luau` of key effects and backgrounds. Places are in panel pixels, with
-- (0, 0) at the panel's top-left.

-- A key.
export type Key = {
    -- Counts from 1, in the keyboard layout's order: row by row, left to right.
    index: number,
    -- Its id, such as "F7", which is the same whatever the key types. Compare it with `keyboard.keys.F7`.
    id: BoardKey,
    -- The middle of the key. In a script effect's `press.key`, it's measured from the press's drawing area.
    center: vector,
    -- The key's width and height.
    size: vector,
    -- How round the key's corners are.
    radius: number,
}

-- The part of `script` that key effects and backgrounds add. Key presses stay on the keyboard, so these
-- scripts can't send `host.luau` messages.
declare extern type Keys extends Keyboard with
    -- Every key on the board, in panel pixels with (0, 0) at the panel's top-left.
    keys: { Key }
    -- Calls `callback` when a key goes down or comes up. `key` is the same table as in `script.keys`.
    on_key: (callback: (key: Key, down: boolean) -> ()) -> ()
end
