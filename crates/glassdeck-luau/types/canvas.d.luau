-- A canvas's `keyboard.luau`, which has a shader key effect's functions plus timers.

-- A shader key effect's `keyboard.luau` has the same, except `every`.
declare extern type Canvas extends ShaderScript with
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now. A
    -- script can have up to 64 timers. Canvases only, not shader key effects.
    every: (seconds: number, callback: () -> ()) -> ()
end

-- `script` in the `keyboard.luau` of a canvas. The script sets the shader's inputs through `inputs`, which
-- has a field for each field of the shader's `[Inputs]` struct, as in `inputs.levels = shown`.
declare script: Canvas
