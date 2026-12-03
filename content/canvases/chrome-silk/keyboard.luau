-- How far the folds have drifted is the canvas clock times the speed, rebased whenever the speed
-- changes so the cloth carries on smoothly.
local speed = 1
local driftedAt, driftedBy = 0, 0
local now = 0

inputs.shimmer = 0.6

script.on_options(function(options)
    driftedBy += (now - driftedAt) * speed
    driftedAt = now
    speed = options.speed
    inputs.shimmer = options.shimmer
end)

script.on_frame(function(frame)
    now = frame.time
    inputs.phase = driftedBy + (now - driftedAt) * speed
end)
