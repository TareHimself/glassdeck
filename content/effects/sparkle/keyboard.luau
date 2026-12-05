local burst = sprite.auto(script.resources.sparkle)
local SIZE_IN_KEY_HEIGHTS = 3

script.on_draw_press(function(ui, press)
    if press.age >= burst.duration then
        press.done()
        return
    end
    local key = press.key
    ui:sprite(burst, { time = press.age, offset = key.center, pivot = 0.5, size = key.size.y * SIZE_IN_KEY_HEIGHTS })
end)
