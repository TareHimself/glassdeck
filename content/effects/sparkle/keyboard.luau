local burst = sprite.auto(script.resources.sparkle)
local SIZE_IN_KEY_HEIGHTS = 3

script.on_draw_press(function(ui, press)
    if press.age >= burst.duration then
        press.done()
        return
    end
    local key = press.key
    local size = key.h * SIZE_IN_KEY_HEIGHTS
    ui:sprite(burst, { time = press.age, x = key.x + (key.w - size) / 2, y = key.y + (key.h - size) / 2, w = size, h = size })
end)
