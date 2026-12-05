-- A canvas's `keyboard.luau`. It has the same API as a shader key effect's, plus timers.

-- The `script` table of a canvas's `keyboard.luau`.
declare extern type Canvas extends ShaderScript with
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now.
    -- A script can have up to 64 timers. Only canvases have timers, not shader key effects.
    every: (seconds: number, callback: () -> ()) -> ()
end

-- This script, with its callbacks.
declare script: Canvas
