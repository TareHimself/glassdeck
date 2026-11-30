-- How far through the field it has flown: speeding up and easing off on a slow cycle.
local distance = 0

script.on.frame(function(frame)
    local speed = 0.55 + 0.35 * math.sin(frame.time * 0.21)
    distance += frame.delta * speed
    inputs.distance = distance
    inputs.speed = speed
end)
