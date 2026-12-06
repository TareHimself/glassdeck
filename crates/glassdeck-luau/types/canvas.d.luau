-- A canvas's `keyboard.luau`.

-- The `script` table of a canvas.
declare extern type Canvas extends Keys with
    -- Calls `callback` for each frame drawn.
    on_frame: (callback: (frame: Frame) -> ()) -> ()
end

-- This script, with its callbacks and the keys.
declare script: Canvas
