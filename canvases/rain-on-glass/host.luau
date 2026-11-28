-- Asks Open-Meteo what the sky is doing when the place changes, and every ten minutes.
local place = { latitude = 0, longitude = 0 }

local function refresh()
    local url = string.format(
        "https://api.open-meteo.com/v1/forecast?latitude=%.3f&longitude=%.3f&current=weather_code",
        place.latitude,
        place.longitude
    )
    local response = net.get(url)
    if not response.ok then
        print("rain on glass:", response.status, response.error)
        return
    end
    keyboard.bridge.weather({ code = json.decode(response.body).current.weather_code })
end

script.on_options(function(options)
    place = { latitude = options.latitude, longitude = options.longitude }
    refresh()
end)

every(600, refresh)
