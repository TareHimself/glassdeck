-- What the `keyboard.luau` beside a shader gets, in a canvas or a shader key effect. It keeps the state
-- and writes the shader's inputs. What the user can set is in `options.luau`, and `host.luau` sends what
-- it needs over `bridge`.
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
