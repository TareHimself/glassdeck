local GROW_SECONDS = 0.15
local FADE_SECONDS = 0.4
local REACH = 0.5

local hue = 200
local heard = false

bridge.on.hue(function(message)
    hue = message.degrees
    if not heard then
        heard = true
        print("Hue clock: the host half is turning the hue")
    end
end)

script.on.draw_press(function(ui: Ui, press: Press)
    local fade = if press.released then 1 - press.released / FADE_SECONDS else 1
    if fade <= 0 then
        press.done()
        return
    end
    local key = press.key
    local out = key.h * REACH * math.min(press.age / GROW_SECONDS, 1)
    ui:rect(key.x - out, key.y - out, key.w + out * 2, key.h + out * 2, { radius = key.radius + out / 2, stroke = color.hsv(hue, 0.7, 1, fade), stroke_width = 3 })
end)
