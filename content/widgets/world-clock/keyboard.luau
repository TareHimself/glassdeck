type City = { name: string, offset: number? }

local DESIGN_W, DESIGN_H = 310, 222

local cities: { City } = {}

bridge.on_cities(function(message)
    cities = message.list
    script.redraw()
end)

-- Redraws as each minute turns, not every second.
local minute = os.time() // 60
script.every(1, function()
    local now = os.time() // 60
    if now ~= minute then
        minute = now
        script.redraw()
    end
end)

local function clock(offset: number?): string
    if offset == nil then
        return "--:--"
    end
    return os.date("!%H:%M", os.time() + offset)
end

local function difference(offset: number?, home: number?): string
    if offset == nil or home == nil then
        return ""
    end
    local minutes = (offset - home) // 60
    local sign = if minutes < 0 then "-" else "+"
    if minutes == 0 then
        return "0h"
    elseif minutes % 60 == 0 then
        return string.format("%s%dh", sign, math.abs(minutes) // 60)
    end
    return string.format("%s%d:%02d", sign, math.abs(minutes) // 60, math.abs(minutes) % 60)
end

script.on_draw(function(ui: Ui)
    local s = math.min(ui.size.x / DESIGN_W, ui.size.y / DESIGN_H)
    local card = { fill = color.hex("#0604146b"), stroke = color.hex("#ffffff1f"), stroke_width = 1, radius = 14 * s }
    local padding = { top = 16 * s, bottom = 16 * s, left = 18 * s, right = 18 * s }
    ui:column({ padding = padding, justify = "between", align = "stretch", fill = card.fill, stroke = card.stroke, stroke_width = card.stroke_width, radius = card.radius }, function()
        ui:text("WORLD CLOCK", { font_size = 12 * s, color = color.hex("#ffffff99") })
        local home = if cities[1] then cities[1].offset else nil
        for i, city in cities do
            ui:row({ gap = 10 * s, align = "end" }, function()
                ui:text(city.name, { font_size = 17 * s, color = color.hex("#ffffffcc"), grow = 1 })
                ui:text(clock(city.offset), { font_size = 30 * s })
                ui:text(if i == 1 then "" else difference(city.offset, home), { font_size = 13 * s, color = color.hex("#ffffff8c"), w = 34 * s })
            end)
        end
    end)
end)
