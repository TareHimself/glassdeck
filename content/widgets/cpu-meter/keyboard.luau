local DESIGN_W, DESIGN_H = 360, 222
local HISTORY = 60

type Meter = { name: string, color: Color, fill: Color, history: { number } }

local meters: { Meter } = {
    { name = "CPU", color = color.hex("#6be7ff"), fill = color.hex("#6be7ff2e"), history = {} },
    { name = "Memory", color = color.hex("#c38bff"), fill = color.hex("#c38bff2e"), history = {} },
}

local function record(meter: Meter, value: number)
    table.insert(meter.history, value)
    if #meter.history > HISTORY then
        table.remove(meter.history, 1)
    end
end

bridge.on_usage(function(usage)
    record(meters[1], usage.cpu)
    record(meters[2], usage.memory)
    script.redraw()
end)

script.on_draw(function(ui: Ui)
    local s = math.min(ui.size.x / DESIGN_W, ui.size.y / DESIGN_H)
    local padding = { top = 16 * s, bottom = 16 * s, left = 18 * s, right = 18 * s }
    local card = { padding = padding, gap = 10 * s, align = "stretch", fill = color.hex("#0604146b"), stroke = color.hex("#ffffff1f"), stroke_width = 1, radius = 14 * s }
    ui:column(card, function()
        ui:text("SYSTEM", { font_size = 12 * s, color = color.hex("#ffffff99") })
        for _, meter in meters do
            local latest = meter.history[#meter.history]
            ui:column({ gap = 4 * s, align = "stretch" }, function()
                ui:row({}, function()
                    ui:text(meter.name, { font_size = 14 * s, color = color.hex("#ffffffbf"), w = "50%" })
                    ui:text(if latest then string.format("%d%%", math.round(latest)) else "--", { font_size = 14 * s, w = "50%", align = "right" })
                end)
                ui:graph(meter.history, { h = 34 * s, w = "100%", min = 0, max = 100, color = meter.color, fill = meter.fill })
            end)
        end
    end)
end)
