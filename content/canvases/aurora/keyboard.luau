local BANDS = 24
local heard = table.create(BANDS, 0)

local bass, mid, treble = 0, 0, 0
local phase = 0

bridge.on_bands(function(bands)
    for i = 1, BANDS do
        heard[i] = bands.levels[i] or 0
    end
end)

local function average(from: number, to: number): number
    local sum = 0
    for i = from, to do
        sum += heard[i]
    end
    return sum / (to - from + 1)
end

-- Moves toward the goal, faster on the way up than the way down, the same at any frame rate.
local function ease(current: number, goal: number, dt: number, rise: number, fall: number): number
    local rate = if goal > current then rise else fall
    return current + (goal - current) * math.min(1, dt * rate)
end

script.on_frame(function(frame)
    local dt = frame.delta
    bass = ease(bass, average(1, 6), dt, 8, 1.5)
    mid = ease(mid, average(7, 16), dt, 6, 1.2)
    treble = ease(treble, average(17, BANDS), dt, 10, 2)

    -- The curtains drift on their own, and sway faster with the music.
    phase += dt * (0.25 + 1.2 * (bass + mid) / 2)

    inputs.bass, inputs.mid, inputs.treble = bass, mid, treble
    inputs.phase = phase
end)
