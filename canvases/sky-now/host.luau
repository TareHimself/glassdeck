-- Asks Open-Meteo for the clouds and when the sun rises and sets, when the place changes and every ten minutes.
local place = { latitude = 0, longitude = 0 }

local function refresh()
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

script.on_options(function(options)
    place = { latitude = options.latitude, longitude = options.longitude }
    refresh()
end)

every(600, refresh)
