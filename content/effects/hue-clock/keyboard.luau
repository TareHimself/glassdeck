local GROW_SECONDS = 0.15
local FADE_SECONDS = 0.4
local REACH = 0.5

local hue = 200
local heard = false

-- Drawing takes colours as "#rrggbbaa"
local function hex(c: Color, alpha: number): string
    local byte = function(value: number) return math.floor(math.clamp(value, 0, 1) * 255 + 0.5) end
    return string.format("#%02x%02x%02x%02x", byte(c.x), byte(c.y), byte(c.z), byte(alpha))
end

bridge.on_hue(function(message)
    hue = message.degrees
    if not heard then
        heard = true
        print("Hue clock: the host half is turning the hue")
    end
end)

script.on_draw_press(function(ui: Ui, press: Press)
    local fade = if press.released then 1 - press.released / FADE_SECONDS else 1
    if fade <= 0 then
        press.done()
        return
    end
    local key = press.key
    local out = key.size.y * REACH * math.min(press.age / GROW_SECONDS, 1)
    ui:rect({
        offset = key.center,
        pivot = 0.5,
        size = key.size + vector.one * out * 2,
        radius = key.radius + out / 2,
        stroke = hex(color.hsv(hue, 0.7, 1), fade),
        stroke_width = 3,
    })
end)
