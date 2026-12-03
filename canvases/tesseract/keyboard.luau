-- Turns a 4D cube in three planes and projects its 16 corners down to the screen, once a frame,
-- along with what's the same for every pixel; the shader only draws the flat shapes they make.
local CORNERS, AXES = 16, 4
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
local inverses, faces = table.create(32, 0), table.create(24, 0)

inputs.first = color.hex("#6be7ff")
inputs.second = color.hex("#c38bff")

script.on_options(function(options)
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

-- In the same order as the shader's: 8 edges for each axis, then 4 faces for each pair of axes.
local function measure()
    local edge, face = 0, 0
    for axis = 0, AXES - 1 do
        local bit = bit32.lshift(1, axis)
        for k = 0, CORNERS - 1 do
            if bit32.band(k, bit) == 0 then
                local x, y = xs[k + bit + 1] - xs[k + 1], ys[k + bit + 1] - ys[k + 1]
                edge += 1
                inverses[edge] = 1 / math.max(x * x + y * y, 1e-6)
            end
        end
    end
    for a = 0, AXES - 1 do
        for b = a + 1, AXES - 1 do
            local across = bit32.bor(bit32.lshift(1, a), bit32.lshift(1, b))
            for k = 0, CORNERS - 1 do
                if bit32.band(k, across) == 0 then
                    local depth = (zs[k + 1] + zs[k + across + 1]) * 0.5
                    face += 1
                    faces[face] = math.clamp(0.11 + 0.035 * depth, 0.04, 0.2)
                end
            end
        end
    end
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
    measure()
    inputs.xs, inputs.ys = xs, ys
    inputs.inverses, inputs.faces = inverses, faces
    inputs.lowest = vector.create(left, bottom)
    inputs.highest = vector.create(right, top)
end)
