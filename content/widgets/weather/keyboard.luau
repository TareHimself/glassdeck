type Day = { day: string, high: number, low: number }

local DESIGN_W, DESIGN_H = 400, 222

local icons = {
    clear = script.resources.icons.clear,
    partly = script.resources.icons.partly_cloudy,
    cloudy = script.resources.icons.cloudy,
    fog = script.resources.icons.fog,
    rain = script.resources.icons.rain,
    snow = script.resources.icons.snow,
    storm = script.resources.icons.storm,
}

local celsius: number? = nil
local code = 0
local place = ""
local days: { Day } = {}

-- WMO weather codes, as Open-Meteo gives them: the words and the icon
local function describe(code: number): (string, Resource)
    if code == 0 then
        return "Clear", icons.clear
    elseif code == 1 then
        return "Mostly clear", icons.partly
    elseif code == 2 then
        return "Partly cloudy", icons.partly
    elseif code == 3 then
        return "Overcast", icons.cloudy
    elseif code <= 48 then
        return "Fog", icons.fog
    elseif code <= 57 then
        return "Drizzle", icons.rain
    elseif code <= 67 then
        return "Rain", icons.rain
    elseif code <= 77 then
        return "Snow", icons.snow
    elseif code <= 82 then
        return "Showers", icons.rain
    elseif code <= 86 then
        return "Snow showers", icons.snow
    end
    return "Thunderstorm", icons.storm
end

local function degrees(value: number): string
    return string.format("%d°", math.round(value))
end

bridge.on_weather(function(weather)
    celsius = weather.celsius
    code = weather.code
    place = weather.place
    days = weather.days
    script.redraw()
end)

script.on_draw(function(ui: Ui)
    local s = math.min(ui.size.x / DESIGN_W, ui.size.y / DESIGN_H)
    local padding = { top = 16 * s, bottom = 16 * s, left = 18 * s, right = 18 * s }
    local card = { padding = padding, gap = 10 * s, justify = "between", align = "stretch", fill = color.hex("#0604146b"), stroke = color.hex("#ffffff1f"), stroke_width = 1, radius = 14 * s }
    ui:column(card, function()
        local sky, icon = describe(code)
        ui:row({ gap = 14 * s, align = "center" }, function()
            if celsius then
                ui:image(icon, { w = 64 * s, h = 64 * s })
            end
            ui:column({ grow = 1 }, function()
                ui:text(if celsius then degrees(celsius) else "--", { font_size = 52 * s })
                if celsius then
                    local where = if place ~= "" then `{sky}, {place}` else sky
                    ui:text(where, { font_size = 15 * s, color = color.hex("#ffffffb3"), w = "100%" })
                end
            end)
        end)
        ui:row({ gap = 6 * s, align = "stretch" }, function()
            for _, day in days do
                local cell = { grow = 1, w = 0, padding = { top = 8 * s, bottom = 8 * s }, gap = 2 * s, align = "center", fill = color.hex("#ffffff0f"), radius = 10 * s }
                ui:column(cell, function()
                    ui:text(day.day, { font_size = 12 * s, color = color.hex("#ffffff99"), w = "100%", align = "center" })
                    ui:text(degrees(day.high), { font_size = 17 * s, w = "100%", align = "center" })
                    ui:text(degrees(day.low), { font_size = 12 * s, color = color.hex("#ffffff80"), w = "100%", align = "center" })
                end)
            end
        end)
    end)
end)
