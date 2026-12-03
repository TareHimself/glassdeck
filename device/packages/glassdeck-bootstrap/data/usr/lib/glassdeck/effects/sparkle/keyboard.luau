local burst = sprite.new(script.resource("sparkle.png"), { cell = { w = 96, h = 96 }, cells = 16 })
local FRAMES_PER_SECOND = 30

script.on.draw_press(function(ui, press)
    local cell = math.floor(press.age * FRAMES_PER_SECOND) + 1
    if cell > burst.cells then
        press.done()
        return
    end
    ui:sprite(burst, { cell = cell, x = 0, y = 0, w = ui.width, h = ui.height })
end)
