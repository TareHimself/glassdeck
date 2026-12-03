local burst = sprite.new(script.resource("sparkle.png"), { cell = { w = 96, h = 96 }, cells = 16 })
local FRAMES_PER_SECOND = 30
local SIZE_IN_KEY_HEIGHTS = 3

script.on.draw_press(function(ui, press)
    local cell = math.floor(press.age * FRAMES_PER_SECOND) + 1
    if cell > burst.cells then
        press.done()
        return
    end
    local key = press.key
    local size = key.h * SIZE_IN_KEY_HEIGHTS
    ui:sprite(burst, { cell = cell, x = key.x + (key.w - size) / 2, y = key.y + (key.h - size) / 2, w = size, h = size })
end)
