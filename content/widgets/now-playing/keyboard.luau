local DESIGN_W, DESIGN_H = 450, 222
local BANDS = 20

local cover = live.resource("cover")

local title, artist, playing = "", "", false
local position: number?, duration: number? = nil, nil
local heardAt = 0
local heard = table.create(BANDS, 0)
local shown = table.create(BANDS, 0)
local animating = false
local smooth = false
-- How far apart band updates arrive; without smooth animation the bars move once per update
local BAND_STEP = 1 / 30

local function settled(): boolean
    for i = 1, BANDS do
        if math.abs(heard[i] - shown[i]) > 0.002 then
            return false
        end
    end
    return true
end

-- Bars jump up to a beat and fall back slowly, like a meter.
local function advance(dt: number)
    local rise, fall = math.min(1, dt * 30), math.min(1, dt * 3)
    for i = 1, BANDS do
        local goal = heard[i]
        shown[i] += (goal - shown[i]) * (if goal > shown[i] then rise else fall)
    end
end

-- Frames every screen refresh until the bars rest and nothing plays; without smooth animation, only
-- for the fall after playback stops, since each band update moves the bars while it plays.
local function animate()
    if animating or (playing and not smooth) then
        return
    end
    animating = true
    local function step(dt: number)
        advance(dt)
        if (playing and smooth) or (not playing and not settled()) then
            script.request_frame(step)
        else
            animating = false
        end
    end
    script.request_frame(step)
end

bridge.on_nowPlaying(function(now)
    local track = now.track
    if track == nil then
        title, artist, playing, position, duration = "", "", false, nil, nil
    else
        title, artist, playing = track.title, track.artist, track.playing
        position, duration = track.position, track.duration
        heardAt = os.clock()
    end
    if not playing then
        table.clear(heard)
        for i = 1, BANDS do
            heard[i] = 0
        end
    end
    animate()
    script.redraw()
end)

bridge.on_bands(function(bands)
    for i = 1, BANDS do
        heard[i] = bands.levels[i] or 0
    end
    if smooth then
        animate()
    else
        advance(BAND_STEP)
        script.redraw()
    end
end)

bridge.on_animation(function(animation)
    smooth = animation.smooth
    animate()
    script.redraw()
end)

local function minutes(seconds: number): string
    local whole = math.max(0, math.floor(seconds))
    return string.format("%d:%02d", whole // 60, whole % 60)
end

-- Where the track is now: the last position heard, moved on while it plays.
local function elapsed(): number?
    if position == nil then
        return nil
    end
    local moved = if playing then os.clock() - heardAt else 0
    return if duration then math.min(duration, position + moved) else position + moved
end

script.on_draw(function(ui: Ui)
    local s = math.min(ui.size.x / DESIGN_W, ui.size.y / DESIGN_H)
    local card = { padding = 16 * s, gap = 16 * s, align = "stretch", fill = color.hex("#0604146b"), stroke = color.hex("#ffffff1f"), stroke_width = 1, radius = 14 * s }
    ui:row(card, function()
        ui:stack({ w = 188 * s }, function()
            ui:rect({ fill = color.hex("#ffffff14"), radius = 12 * s, w = "100%", h = "100%" })
            ui:image(cover, { w = "100%", h = "100%", radius = 12 * s })
            ui:row({ position = "absolute", left = 10 * s, top = 10 * s, padding = { top = 3 * s, bottom = 3 * s, left = 8 * s, right = 8 * s }, fill = color.hex("#06041499"), radius = 6 * s }, function()
                ui:text("LIVE", { font_size = 11 * s })
            end)
        end)
        ui:column({ grow = 1, w = 0, justify = "between", align = "stretch" }, function()
            ui:column({ gap = 6 * s, align = "stretch" }, function()
                ui:text("NOW PLAYING", { font_size = 12 * s, color = color.hex("#ffffff99") })
                if title == "" then
                    ui:text("Nothing playing", { font_size = 26 * s, color = color.hex("#ffffff80"), w = "100%" })
                    return
                end
                ui:text(title, { font_size = 26 * s, w = "100%", overflow = "scroll", color = if playing then color.hex("#ffffff") else color.hex("#ffffffa0") })
                ui:text(artist, { font_size = 16 * s, w = "100%", color = color.hex("#ffffffb3") })
            end)
            if title == "" then
                return
            end
            ui:column({ gap = 6 * s, align = "stretch" }, function()
                ui:box({ h = 40 * s, w = "100%" }, function(box)
                    local gap = 3 * s
                    local w = (box.size.x - gap * (BANDS - 1)) / BANDS
                    for i = 1, BANDS do
                        local h = math.max(2 * s, shown[i] * box.size.y)
                        ui:rect({
                            offset = vector.create((i - 1) * (w + gap), box.size.y),
                            pivot = vector.create(0, 1),
                            size = vector.create(w, h),
                            fill = color.hex("#7ca9ff"),
                            radius = 2 * s,
                        })
                    end
                end)
                local at, length = elapsed(), duration
                if at and length and length > 0 then
                    local done = at / length
                    ui:box({ h = 4 * s, w = "100%" }, function(box)
                        local track = box.size
                        ui:rect({ fill = color.hex("#ffffff26"), radius = track.y / 2 })
                        ui:rect({ size = vector.create(track.x * done, track.y), fill = color.hex("#e9edf3"), radius = track.y / 2 })
                    end)
                    ui:row({}, function()
                        ui:text(minutes(at), { font_size = 12 * s, color = color.hex("#ffffff8c"), w = "50%" })
                        ui:text(minutes(length), { font_size = 12 * s, color = color.hex("#ffffff8c"), w = "50%", align = "right" })
                    end)
                end
            end)
        end)
    end)
end)
