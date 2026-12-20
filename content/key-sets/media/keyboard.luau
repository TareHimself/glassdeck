local INK = color.hex("#e6e8ee")

local function icon(svg: string)
    local shape = path.svg(svg)
    return function(key: Key, ui: Ui)
        local side = math.min(ui.size.x, ui.size.y) * 0.46
        ui:path(shape, { offset = ui.size / 2, pivot = 0.5, size = side, viewbox = { size = 24 }, stroke = INK, stroke_width = side / 12 })
    end
end

local function sends(code: string)
    return function(key: Key)
        script.send(code)
    end
end

script.keys.prev.on_draw(icon("M18 6v12l-9-6z M7 6v12"))
script.keys.prev.on_pressed(sends("KC_MEDIA_PREV_TRACK"))

script.keys.play.on_draw(icon("M8 5v14l11-7z"))
script.keys.play.on_pressed(sends("KC_MEDIA_PLAY_PAUSE"))

script.keys.next.on_draw(icon("M6 6v12l9-6z M17 6v12"))
script.keys.next.on_pressed(sends("KC_MEDIA_NEXT_TRACK"))

script.keys.mute.on_draw(icon("M4 9h4l5-4v14l-5-4H4z M17 9l4 6 M21 9l-4 6"))
script.keys.mute.on_pressed(sends("KC_AUDIO_MUTE"))

script.keys.vol_down.on_draw(icon("M4 9h4l5-4v14l-5-4H4z M17 12h4"))
script.keys.vol_down.on_pressed(sends("KC_AUDIO_VOL_DOWN"))

script.keys.vol_up.on_draw(icon("M4 9h4l5-4v14l-5-4H4z M17 12h4 M19 10v4"))
script.keys.vol_up.on_pressed(sends("KC_AUDIO_VOL_UP"))
