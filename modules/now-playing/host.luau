-- Sends the track every second, the cover only when the track changes, and the spectrum 30 times a
-- second while it plays.
local COVER_SIDE = 256
local BANDS = 20

local sent_track: number? = nil

script.on.options(function(options)
    keyboard.bridge.animation({ smooth = options.smooth })
end)
local playing = false

script.every(1, function()
    local now = media.current()
    if now == nil then
        if sent_track ~= nil then
            live.clear("cover")
            sent_track = nil
        end
        playing = false
        keyboard.bridge.nowPlaying({})
        return
    end
    if now.track ~= sent_track then
        sent_track = now.track
        if now.cover ~= nil then
            live.put("cover", image.fill(now.cover, COVER_SIDE, COVER_SIDE))
        else
            live.clear("cover")
        end
    end
    playing = now.playing
    keyboard.bridge.nowPlaying({
        track = { title = now.title, artist = now.artist, playing = now.playing, position = now.position, duration = now.duration },
    })
end)

script.every(1 / 30, function()
    if playing then
        keyboard.bridge.bands({ levels = audio.bands(BANDS) })
    end
end)
