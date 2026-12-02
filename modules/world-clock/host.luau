-- Finds each city by name, then asks Open-Meteo for its time zone's offset; when the cities change, and
-- every hour for daylight saving.
type Place = { name: string, latitude: number, longitude: number }
type City = { name: string, offset: number? }

local names: { string } = {}

-- Open-Meteo's place search: the best match for a name, or nil when nothing matches.
local function find(name: string): Place?
    local query = (string.gsub(name, "[^%w%-%._~]", function(c)
        return string.format("%%%02X", string.byte(c))
    end))
    local response = net.get(`https://geocoding-api.open-meteo.com/v1/search?name={query}&count=1`)
    if not response.ok then
        print("world clock: finding", name, response.status, response.error)
        return nil
    end
    local results = json.decode(response.body).results
    if results == nil or #results == 0 then
        print(`world clock: no place called {name}`)
        return nil
    end
    local best = results[1]
    return { name = best.name, latitude = best.latitude, longitude = best.longitude }
end

local function offset(place: Place): number?
    local url = string.format(
        "https://api.open-meteo.com/v1/forecast?latitude=%.3f&longitude=%.3f&timezone=auto&forecast_days=1",
        place.latitude,
        place.longitude
    )
    local response = net.get(url)
    if not response.ok then
        print("world clock:", place.name, response.status, response.error)
        return nil
    end
    return json.decode(response.body).utc_offset_seconds
end

local function refresh()
    local list: { City } = {}
    for _, name in names do
        if name ~= "" then
            local place = find(name)
            table.insert(list, if place then { name = place.name, offset = offset(place) } else { name = name, offset = nil })
        end
    end
    keyboard.bridge.cities({ list = list })
end

script.on.options(function(options)
    names = { options.home, options.second, options.third }
    refresh()
end)

script.every(3600, refresh)
