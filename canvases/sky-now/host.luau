-- Finds the place by name, then asks Open-Meteo for the clouds and when the sun rises and sets; when the
-- place changes and every ten minutes.
type Place = { name: string, latitude: number, longitude: number }

local place: Place? = nil

-- Open-Meteo's place search: the best match for a name, or nil when nothing matches.
local function find(name: string): Place?
    local query = (string.gsub(name, "[^%w%-%._~]", function(c)
        return string.format("%%%02X", string.byte(c))
    end))
    local response = net.get(`https://geocoding-api.open-meteo.com/v1/search?name={query}&count=1`)
    if not response.ok then
        print("sky now: finding", name, response.status, response.error)
        return nil
    end
    local results = json.decode(response.body).results
    if results == nil or #results == 0 then
        print(`sky now: no place called {name}`)
        return nil
    end
    local best = results[1]
    return { name = best.name, latitude = best.latitude, longitude = best.longitude }
end

local function refresh()
    if place == nil then
        return
    end
    local url = string.format(
        "https://api.open-meteo.com/v1/forecast?latitude=%.3f&longitude=%.3f&current=cloud_cover,weather_code"
            .. "&daily=sunrise,sunset&timeformat=unixtime&timezone=auto&past_days=1&forecast_days=2",
        place.latitude,
        place.longitude
    )
    local response = net.get(url)
    if not response.ok then
        print("sky now:", response.status, response.error)
        return
    end
    local answer = json.decode(response.body)
    keyboard.bridge.sky({
        sunrises = answer.daily.sunrise,
        sunsets = answer.daily.sunset,
        cloud = answer.current.cloud_cover / 100,
        code = answer.current.weather_code,
    })
end

script.on.options(function(options)
    place = find(options.place)
    refresh()
end)

script.every(600, refresh)
