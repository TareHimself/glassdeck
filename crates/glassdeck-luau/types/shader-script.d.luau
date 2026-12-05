-- keyboard.luau beside a shader, in a canvas or a shader key effect: it keeps the state and writes the
-- shader's inputs. What the user can set lives in options.luau; the host half sends what it needs over bridge.
-- Callbacks are registered with a call, script.on_frame(function(frame) ... end), so their parameters are typed.
-- `inputs` comes from the shader's [Inputs].
-- Vectors come from Luau's own vector.create(x, y, z?, w?).

-- sRGB from 0 to 1, as r, g, b, a in a vector
export type Color = vector

-- What script.on_frame's callback gets
export type Frame = {
    -- seconds since the canvas started
    time: number,
    -- seconds since the last frame
    delta: number,
    -- frames since the canvas started, from 0
    index: number,
}

-- Colours for the shader's inputs
declare color: {
    -- "#rgb", "#rrggbb" or "#rrggbbaa"
    hex: (text: string) -> Color,
    -- 0 to 255 each; alpha defaults to 255
    rgb: (r: number, g: number, b: number, a: number?) -> Color,
    -- hue in degrees, saturation and value 0 to 1; alpha defaults to 1
    hsv: (h: number, s: number, v: number, a: number?) -> Color,
}

-- Wanders around centre by up to amount: x follows sin(t * speed.x + phase.x), y cos(t * speed.y + phase.y)
declare function drift(t: number, centre: vector, amount: vector, speed: vector, phase: vector?): vector

-- The script table of a shader key effect's keyboard.luau. A canvas's adds timers to it.
declare extern type ShaderScript extends OptionsEvent with
    -- Called each frame it draws: always for a canvas, only while a key is pressed for a key effect
    on_frame: (callback: (frame: Frame) -> ()) -> ()
end

-- Messages from the host half (bridge.luau): bridge.on_<message>(callback)
declare bridge: MessagesHeard

-- The host half: host.bridge.<message>(value) sends it one (bridge.luau)
declare host: { bridge: MessagesSent }
