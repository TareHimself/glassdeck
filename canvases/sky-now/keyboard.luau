-- Until Open-Meteo answers: the sun up at six and down at six by the keyboard's own clock, a few clouds.
local GUESSED_SUNRISE_HOUR, GUESSED_SUNSET_HOUR = 6, 18
local GUESSED_CLOUD = 0.3

type Times = { sunrises: { number }, sunsets: { number } }

local times: Times? = nil
local cloudGoal, cloud = GUESSED_CLOUD, GUESSED_CLOUD
local wetGoal, wet = 0, 0

local function rainy(code: number): boolean
    return (code >= 51 and code <= 67) or (code >= 80 and code <= 82) or code >= 95
end

bridge.on.sky(function(sky)
    times = { sunrises = sky.sunrises, sunsets = sky.sunsets }
    cloudGoal = sky.cloud
    wetGoal = if rainy(sky.code) then 1 else 0
end)

-- From the guessed times: the share of the day gone since sunrise, or of the night since sunset.
local function guessed(now: number): (number, number)
    local t = os.date("*t", now)
    local hours = t.hour + t.min / 60
    local dayLength = GUESSED_SUNSET_HOUR - GUESSED_SUNRISE_HOUR
    local f = (hours - GUESSED_SUNRISE_HOUR) / dayLength
    if f >= 0 and f <= 1 then
        return math.sin(math.pi * f), f
    end
    local sinceSunset = (hours - GUESSED_SUNSET_HOUR) % 24
    return -math.sin(math.pi * sinceSunset / (24 - dayLength)), 1
end

-- Where the sun is: height from -1 (midnight) through 0 (on the horizon) to 1 (noon), and how far across
-- the sky it has come, 0 at sunrise to 1 at sunset.
local function sun(now: number): (number, number)
    if times == nil then
        return guessed(now)
    end
    for k = 1, #times.sunrises do
        local rise, set = times.sunrises[k], times.sunsets[k]
        local nextRise = times.sunrises[k + 1]
        if now >= rise and now <= set then
            local f = (now - rise) / (set - rise)
            return math.sin(math.pi * f), f
        elseif nextRise and now > set and now < nextRise then
            return -math.sin(math.pi * (now - set) / (nextRise - set)), 1
        end
    end
    return guessed(now)
end

script.on.frame(function(frame)
    local rate = math.min(1, frame.delta * 0.2)
    cloud += (cloudGoal - cloud) * rate
    wet += (wetGoal - wet) * rate
    local height, across = sun(os.time())
    inputs.height = height
    inputs.across = across
    inputs.cloud = cloud
    inputs.wet = wet
end)
