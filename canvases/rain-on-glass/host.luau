-- Finds the place by name, then asks Open-Meteo what the sky is doing when the place changes, and every
-- ten minutes.
type Place = { name: string, latitude: number, longitude: number }

local place: Place? = nil

-- Open-Meteo's place search: the best match for a name, or nil when nothing matches.
local function find(name: string): Place?
    local query = (string.gsub(name, "[^%w%-%._~]", function(c)
        return string.format("%%%02X", string.byte(c))
    end))
    local response = net.get(`https://geocoding-api.open-meteo.com/v1/search?name={query}&count=1`)
    if not response.ok then
        print("rain on glass: finding", name, response.status, response.error)
        return nil
    end
    local results = json.decode(response.body).results
    if results == nil or #results == 0 then
        print(`rain on glass: no place called {name}`)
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

script.on.options(function(options)
    place = find(options.place)
    refresh()
end)

script.every(600, refresh)
