-- Finds the place by name, then asks Open-Meteo for the weather and the next five days when the place
-- changes, and every ten minutes.
local DAYS = 5

type Place = { name: string, latitude: number, longitude: number }

local place: Place? = nil

-- Open-Meteo's place search: the best match for a name, or nil when nothing matches.
local function find(name: string): Place?
    local query = (string.gsub(name, "[^%w%-%._~]", function(c)
        return string.format("%%%02X", string.byte(c))
    end))
    local response = net.get(`https://geocoding-api.open-meteo.com/v1/search?name={query}&count=1`)
    if not response.ok then
        print("weather: finding", name, response.status, response.error)
        return nil
    end
    local results = json.decode(response.body).results
    if results == nil or #results == 0 then
        print(`weather: no place called {name}`)
        return nil
    end
    local best = results[1]
    return { name = best.name, latitude = best.latitude, longitude = best.longitude }
end

local function weekday(date: string): string
    local year, month, day = string.match(date, "(%d+)-(%d+)-(%d+)")
    return os.date("%a", os.time({ year = assert(tonumber(year)), month = assert(tonumber(month)), day = assert(tonumber(day)), hour = 12 }))
end

local function refresh()
    if place == nil then
        return
    end
    local url = string.format(
        "https://api.open-meteo.com/v1/forecast?latitude=%.3f&longitude=%.3f&current=temperature_2m,weather_code"
            .. "&daily=temperature_2m_max,temperature_2m_min,weather_code&timezone=auto&forecast_days=%d",
        place.latitude,
        place.longitude,
        DAYS
    )
    local response = net.get(url)
    if not response.ok then
        print("weather:", response.status, response.error)
        return
    end
    local answer = json.decode(response.body)
    local days = {}
    for i, date in answer.daily.time do
        days[i] = { day = weekday(date), high = answer.daily.temperature_2m_max[i], low = answer.daily.temperature_2m_min[i] }
    end
    keyboard.bridge.weather({
        celsius = answer.current.temperature_2m,
        code = answer.current.weather_code,
        place = place.name,
        days = days,
    })
end

script.on_options(function(options)
    place = find(options.place)
    refresh()
end)

script.every(600, refresh)
