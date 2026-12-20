local INK = color.hex("#e6e8ee")

local function icon(svg: string)
    local shape = path.svg(svg)
    return function(key: Key, ui: Ui)
        local side = math.min(ui.size.x, ui.size.y) * 0.46
        ui:path(shape, { offset = ui.size / 2, pivot = 0.5, size = side, viewbox = { size = 24 }, stroke = INK, stroke_width = side / 12 })
    end
end

-- Holds each code in turn, then lets them go in reverse, as a shortcut is typed.
local function presses(codes: { string })
    return function(key: Key)
        for _, code in codes do
            script.hold(code)
        end
        for i = #codes, 1, -1 do
            script.release(codes[i])
        end
    end
end

script.keys.lock.on_draw(icon("M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z M8 11V8a4 4 0 0 1 8 0v3"))
script.keys.lock.on_pressed(presses({ "KC_LEFT_GUI", "KC_L" }))

script.keys.dim.on_draw(icon("M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6z M12 4v2 M12 18v2 M4 12h2 M18 12h2"))
script.keys.dim.on_pressed(presses({ "KC_BRIGHTNESS_DOWN" }))

script.keys.bright.on_draw(icon("M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8z M12 2v3 M12 19v3 M2 12h3 M19 12h3 M5 5l2 2 M17 17l2 2 M5 19l2-2 M17 7l2-2"))
script.keys.bright.on_pressed(presses({ "KC_BRIGHTNESS_UP" }))

script.keys.sleep.on_draw(icon("M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"))
script.keys.sleep.on_pressed(presses({ "KC_SYSTEM_SLEEP" }))
