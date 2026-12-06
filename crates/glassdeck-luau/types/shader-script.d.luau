-- The `keyboard.luau` beside a shader, in a canvas or a shader key effect. It sets the shader's inputs
-- through `inputs`, which has a field for each field of the shader's `[Inputs]` struct.

-- What `script.on_frame` passes to its callback.
export type Frame = {
    -- Seconds since the canvas started.
    time: number,
    -- Seconds since the last frame.
    delta: number,
    -- Frames since the canvas started, counting from 0.
    index: number,
}

-- Moves around `centre` by up to `amount` as `t` grows. `x` follows `sin(t * speed.x + phase.x)` and `y`
-- follows `cos(t * speed.y + phase.y)`.
declare function drift(t: number, centre: vector, amount: vector, speed: vector, phase: vector?): vector

-- `script` in a shader key effect's `keyboard.luau`. A canvas's also has `every`.
declare extern type ShaderScript extends OptionsEvent with
    -- Calls `callback` for each frame drawn. A canvas draws all the time, and a shader key effect only while
    -- a key is pressed.
    on_frame: (callback: (frame: Frame) -> ()) -> ()
end

-- Messages from `host.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- `host.bridge.<message>(value)` sends `host.luau` one of the messages in `bridge.luau`.
declare host: { bridge: MessagesSent }
