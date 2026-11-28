-- Open-Meteo knows each place's time zone; asked when the cities change, and every hour for daylight saving.
type Place = { name: string, latitude: number, longitude: number }

local places: { Place } = {}

local function offsetsUrl(place: Place): string
    return string.format(
        "https://api.open-meteo.com/v1/forecast?latitude=%.3f&longitude=%.3f&timezone=auto&forecast_days=1",
        place.latitude,
        place.longitude
    )
end

local function refresh()
    local named: { Place } = {}
    for _, place in places do
        if place.name ~= "" then
            table.insert(named, place)
        end
    end
    local urls: { string | Request } = {}
    for i, place in named do
        urls[i] = offsetsUrl(place)
    end
    local list: { { name: string, offset: number? } } = {}
    for i, response in net.all(urls) do
        local offset = nil
        if response.ok then
            offset = json.decode(response.body).utc_offset_seconds
        else
            print("world clock:", named[i].name, response.status, response.error)
        end
        list[i] = { name = named[i].name, offset = offset }
    end
    keyboard.bridge.cities({ list = list })
end

script.on_options(function(options)
    places = { options.home, options.second, options.third }
    refresh()
end)

every(3600, refresh)
