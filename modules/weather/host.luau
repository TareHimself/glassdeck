-- Asks Open-Meteo for the weather and the next five days when the place changes, and every ten minutes.
local DAYS = 5

local place = { name = "", latitude = 0, longitude = 0 }

local function weekday(date: string): string
    local year, month, day = string.match(date, "(%d+)-(%d+)-(%d+)")
    return os.date("%a", os.time({ year = assert(tonumber(year)), month = assert(tonumber(month)), day = assert(tonumber(day)), hour = 12 }))
end

local function refresh()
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
    place = { name = options.place, latitude = options.latitude, longitude = options.longitude }
    refresh()
end)

every(600, refresh)
