type Phase = "work" | "break"
type Timer = { phase: Phase, ends: number, work: number, rest: number }

-- Keeps the countdown running across a hot reload.
local timer: Timer = script.saved or { phase = "work", ends = os.time() + 25 * 60, work = 25 * 60, rest = 5 * 60 }

local function length(): number
    return if timer.phase == "work" then timer.work else timer.rest
end

script.every(1, function()
    script.redraw()
end)

-- options.luau's options, forwarded as they are (no host.luau). New lengths apply from the next
-- phase; the one running keeps its end.
script.on_options(function(options)
    timer.work, timer.rest = options.work_minutes * 60, options.break_minutes * 60
    script.redraw()
end)

script.on_unload(function()
    return timer
end)

script.on_draw(function(ui: Ui)
    local now = os.time()
    if now >= timer.ends then
        timer.phase = if timer.phase == "work" then "break" else "work"
        timer.ends = now + length()
    end
    local left = timer.ends - now
    local size = math.min(ui.size.x, ui.size.y)
    local center, r = ui.size / 2, size / 2 - 10
    local phase_color = if timer.phase == "work" then color.hex("#ff6b5c") else color.hex("#5cd68a")
    ui:arc(center, r, 0, 360, { width = 8, color = color.hex("#ffffff30") })
    ui:arc(center, r, 0, 360 * left / length(), { width = 8, color = phase_color })
    local top_middle = vector.create(0.5, 0)
    ui:text(string.format("%d:%02d", left // 60, left % 60), {
        offset = center - vector.create(0, size * 0.14),
        pivot = top_middle,
        font_size = size * 0.22,
    })
    ui:text(timer.phase, { offset = center + vector.create(0, size * 0.1), pivot = top_middle, font_size = size * 0.1, color = phase_color })
end)
