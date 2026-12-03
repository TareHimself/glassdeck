local SECONDS_PER_TURN = 30
local STEPS = 60

local step = 0
script.every(SECONDS_PER_TURN / STEPS, function()
    step = (step + 1) % STEPS
    keyboard.bridge.hue({ degrees = step * 360 / STEPS })
end)
