-- Turns a 4D cube in three planes and projects its 16 corners down to the screen, once a frame; the
-- shader only draws the flat shapes they make.
local CORNERS = 16
-- Radians a second each plane turns at speed 1, chosen so the motion never quite repeats
local XY_RATE, ZW_RATE, XW_RATE = 0.21, 0.57, 0.13
-- How far the 4D eye sits from the cube, and the 3D camera's distance and lens
local EYE_4D, CAMERA, LENS = 3.2, 7, 2.8
-- A fixed tilt, so the cube is seen from a little above and to the side
local TILT_X, TILT_Y = 0.45, 0.6

-- How far the cube has turned is the canvas clock times the speed, rebased whenever the speed
-- changes so it carries on smoothly from where it was.
local speed = 1
local turnedAt, turnedBy = 0, 0
local now = 0
local xs, ys, zs = table.create(CORNERS, 0), table.create(CORNERS, 0), table.create(CORNERS, 0)

inputs.first = color.hex("#6be7ff")
inputs.second = color.hex("#c38bff")

bridge.on.options(function(options)
    turnedBy += (now - turnedAt) * speed
    turnedAt = now
    speed = options.speed
    inputs.first = options.first
    inputs.second = options.second
end)

-- Corner k of the cube has coordinate -1 or 1 on each axis, from its bits: x is bit 0, w is bit 3.
local function axis(k: number, bit: number): number
    return bit32.extract(k, bit) * 2 - 1
end

local function turned(a: number, b: number, angle: number): (number, number)
    local c, s = math.cos(angle), math.sin(angle)
    return a * c - b * s, a * s + b * c
end

local cx, sx = math.cos(TILT_X), math.sin(TILT_X)
local cy, sy = math.cos(TILT_Y), math.sin(TILT_Y)

script.on_frame(function(frame)
    now = frame.time
    local progress = turnedBy + (now - turnedAt) * speed
    local xy, zw, xw = progress * XY_RATE, progress * ZW_RATE, progress * XW_RATE
    local left: number, bottom: number, right: number, top: number = math.huge, math.huge, -math.huge, -math.huge
    for k = 0, CORNERS - 1 do
        local x, y, z, w = axis(k, 0), axis(k, 1), axis(k, 2), axis(k, 3)
        x, y = turned(x, y, xy)
        z, w = turned(z, w, zw)
        x, w = turned(x, w, xw)
        -- 4D to 3D: nearer in w looks bigger
        local s = EYE_4D / (EYE_4D + 0.4 - w)
        x, y, z = x * s, y * s, z * s
        x, z = x * cy + z * sy, z * cy - x * sy
        y, z = y * cx - z * sx, y * sx + z * cx
        -- 3D to the screen, where the screen's height runs from -1 to 1
        local f = LENS / (CAMERA - z)
        xs[k + 1], ys[k + 1], zs[k + 1] = x * f, y * f, z
        left = math.min(left, x * f)
        right = math.max(right, x * f)
        bottom = math.min(bottom, y * f)
        top = math.max(top, y * f)
    end
    inputs.xs, inputs.ys, inputs.zs = xs, ys, zs
    inputs.lowest = vector.create(left, bottom)
    inputs.highest = vector.create(right, top)
end)
