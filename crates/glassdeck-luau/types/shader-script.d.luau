-- The `keyboard.luau` beside a shader, in a canvas or a shader key effect. It keeps the state and writes the
-- shader's inputs. What the user can set lives in `options.luau`, and the host half sends what it needs
-- over `bridge`.
-- You register callbacks with a call, as in `script.on_frame(function(frame) ... end)`, so their
-- parameters are typed.
-- `inputs` comes from the shader's `[Inputs]`.
-- Make vectors with Luau's own `vector.create(x, y, z?, w?)`.

-- What `script.on_frame`'s callback gets.
export type Frame = {
    -- Seconds since the canvas started.
    time: number,
    -- Seconds since the last frame.
    delta: number,
    -- Frames since the canvas started, counting from 0.
    index: number,
}

-- Wanders around `centre` by up to `amount`. `x` follows `sin(t * speed.x + phase.x)` and `y` follows
-- `cos(t * speed.y + phase.y)`.
declare function drift(t: number, centre: vector, amount: vector, speed: vector, phase: vector?): vector

-- The `script` table of a shader key effect's `keyboard.luau`. A canvas's adds timers to it.
declare extern type ShaderScript extends OptionsEvent with
    -- Calls `callback` for each frame drawn: always for a canvas, and only while a key is pressed for a
    -- key effect.
    on_frame: (callback: (frame: Frame) -> ()) -> ()
end

-- Messages from the host half, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- The host half. `host.bridge.<message>(value)` sends it one of the messages in `bridge.luau`.
declare host: { bridge: MessagesSent }
