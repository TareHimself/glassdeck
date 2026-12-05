-- keyboard.luau in a canvas: shader-script.d.luau's API, plus timers.

-- The script table of a canvas's keyboard.luau
declare extern type Canvas extends ShaderScript with
    -- calls callback each time that many seconds pass, the first time one interval from now, until the script stops; up to 64 timers
    every: (seconds: number, callback: () -> ()) -> ()
end

-- This script: its callbacks
declare script: Canvas
