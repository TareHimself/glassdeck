local INK = color.hex("#e6e8ee")

local function icon(svg: string)
    local shape = path.svg(svg)
    return function(key: Key, ui: Ui)
        local side = math.min(ui.size.x, ui.size.y) * 0.46
        ui:path(shape, { offset = ui.size / 2, pivot = 0.5, size = side, viewbox = { size = 24 }, stroke = INK, stroke_width = side / 12 })
    end
end

local function sends(id: SendKey)
    return function(key: Key)
        keyboard.send(id)
    end
end

script.actions.prev.on_draw(icon("M18 6v12l-9-6z M7 6v12"))
script.actions.prev.on_pressed(sends(keyboard.keys.PreviousTrack))

script.actions.play.on_draw(icon("M8 5v14l11-7z"))
script.actions.play.on_pressed(sends(keyboard.keys.PlayPause))

script.actions.next.on_draw(icon("M6 6v12l9-6z M17 6v12"))
script.actions.next.on_pressed(sends(keyboard.keys.NextTrack))

script.actions.mute.on_draw(icon("M4 9h4l5-4v14l-5-4H4z M17 9l4 6 M21 9l-4 6"))
script.actions.mute.on_pressed(sends(keyboard.keys.Mute))

script.actions.vol_down.on_draw(icon("M4 9h4l5-4v14l-5-4H4z M17 12h4"))
script.actions.vol_down.on_pressed(sends(keyboard.keys.VolumeDown))

script.actions.vol_up.on_draw(icon("M4 9h4l5-4v14l-5-4H4z M17 12h4 M19 10v4"))
script.actions.vol_up.on_pressed(sends(keyboard.keys.VolumeUp))
