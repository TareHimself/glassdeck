local INK = color.hex("#e6e8ee")

local function icon_key(id: string, title: string, code: string, icon: string)
    local shape = path.svg(icon)
    script.key(id, {
        title = title,
        prevents_default = true,
        create = function(key: Key)
            key.on_draw(function(ui: Ui)
                local side = math.min(ui.size.x, ui.size.y) * 0.46
                ui:path(shape, { offset = ui.size / 2, pivot = 0.5, size = side, viewbox = { size = 24 }, stroke = INK, stroke_width = side / 12 })
            end)
            key.on_press(function(down: boolean)
                if down then
                    script.send(code)
                end
            end)
        end,
    })
end

icon_key("prev", "Previous", "KC_MEDIA_PREV_TRACK", "M18 6v12l-9-6z M7 6v12")
icon_key("play", "Play", "KC_MEDIA_PLAY_PAUSE", "M8 5v14l11-7z")
icon_key("next", "Next", "KC_MEDIA_NEXT_TRACK", "M6 6v12l9-6z M17 6v12")
icon_key("mute", "Mute", "KC_AUDIO_MUTE", "M4 9h4l5-4v14l-5-4H4z M17 9l4 6 M21 9l-4 6")
icon_key("vol-down", "Volume down", "KC_AUDIO_VOL_DOWN", "M4 9h4l5-4v14l-5-4H4z M17 12h4")
icon_key("vol-up", "Volume up", "KC_AUDIO_VOL_UP", "M4 9h4l5-4v14l-5-4H4z M17 12h4 M19 10v4")
