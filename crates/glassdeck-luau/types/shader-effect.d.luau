-- A shader key effect's `keyboard.luau`.

-- The `script` table of a shader key effect.
declare extern type ShaderEffect extends Keys with
    -- Calls `callback` for each frame drawn, which is only while a press is showing.
    on_frame: (callback: (frame: Frame) -> ()) -> ()
end

-- This script, with its callbacks and the keys.
declare script: ShaderEffect
