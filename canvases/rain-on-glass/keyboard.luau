-- How wet the glass is before the weather arrives
local UNTIL_THE_WEATHER = 0.5

local goal = UNTIL_THE_WEATHER
local rain = UNTIL_THE_WEATHER

-- How hard it rains for a WMO weather code; a dry sky still leaves a few drops on the glass.
local function intensity(code: number): number
    if code <= 3 then
        return 0.12
    elseif code <= 48 then
        return 0.25
    elseif code <= 55 then
        return 0.4
    elseif code <= 57 then
        return 0.5
    elseif code == 61 or code == 66 then
        return 0.55
    elseif code == 63 then
        return 0.75
    elseif code <= 67 then
        return 0.95
    elseif code <= 77 then
        return 0.3
    elseif code <= 82 then
        return 0.8
    elseif code <= 86 then
        return 0.35
    end
    return 1
end

bridge.on.weather(function(weather)
    goal = intensity(weather.code)
end)

script.on.frame(function(frame)
    -- The glass gets wetter or dries over half a minute or so, not at once.
    rain += (goal - rain) * math.min(1, frame.delta * 0.1)
    inputs.rain = rain
end)
