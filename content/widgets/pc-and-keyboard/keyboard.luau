local DESIGN_W, DESIGN_H = 760, 224
local VALUE_W = 104
local GB = 1024 ^ 3
local FULL_BAR_CELSIUS = 100

local PC_COLOR = color.hex("#5be3c2")
local KEYBOARD_COLOR = color.hex("#b48bff")
local CARD = color.hex("#040a1480")
local EDGE = color.hex("#ffffff21")
local CHIP = color.hex("#ffffff8c")
local LABEL = color.hex("#ffffffb8")
local TRACK = color.hex("#ffffff1a")

local icons = {
    cpu = path.svg("M3.5 3.5h9v9h-9z M6 6h4v4H6z M6 1v2.5M10 1v2.5M6 12.5V15M10 12.5V15M1 6h2.5M1 10h2.5M12.5 6H15M12.5 10H15"),
    gpu = path.svg("M1.5 4.5h13v7h-13z M7.5 8a2 2 0 1 1-4 0a2 2 0 1 1 4 0z M10 6.5h2.5M10 9.5h2.5 M3 11.5V14"),
    memory = path.svg("M1.5 4.5h13v6h-13z M4.5 6.5v2M7 6.5v2M9.5 6.5v2M12 6.5v2 M3.5 10.5v2M6 10.5v2M10 10.5v2M12.5 10.5v2"),
    vram = path.svg("M4.5 2.5h7v11h-7z M2 5h2.5M2 8h2.5M2 11h2.5M11.5 5H14M11.5 8H14M11.5 11H14"),
    temperature = path.svg("M8 2a1.6 1.6 0 0 1 1.6 1.6v5.7a3 3 0 1 1-3.2 0V3.6A1.6 1.6 0 0 1 8 2z M8 7v4"),
}

type Row = { icon: Path, label: string, value: string, fraction: number }
type Machine = { name: string, chip: string, color: Color, rows: { Row } }

local function row(icon: Path, label: string, value: string, fraction: number): Row
    return { icon = icon, label = label, value = value, fraction = math.clamp(fraction, 0, 1) }
end

local function percent(value: number?): string
    return if value then `{math.round(value)}%` else "--"
end

local function fraction(value: number?): number
    return (value or 0) / 100
end

local function share(part: number, whole: number): number
    return if whole > 0 then part / whole else 0
end

local function amount(used: number, total: number): string
    return string.format("%.1f / %d GB", used / GB, math.round(total / GB))
end

local function degrees(celsius: number?): string
    if celsius == nil then
        return "--"
    end
    return tostring(math.round(if locale.temperature == "F" then celsius * 9 / 5 + 32 else celsius))
end

local function sensor(sensors: { Temperature }, names: { string }): number?
    for _, found in sensors do
        local lowered = string.lower(found.name)
        for _, name in names do
            if string.find(lowered, name, 1, true) then
                return found.celsius
            end
        end
    end
    return nil
end

local function read_keyboard(): Machine
    local cpu = system.cpu()
    local gpu = system.gpu()
    local memory = system.memory()
    local sensors = system.temperatures()
    local cpu_celsius = sensor(sensors, { "cpu", "soc" })
    local gpu_celsius = sensor(sensors, { "gpu" })
    local temperatures = if cpu_celsius or gpu_celsius
        then `{degrees(cpu_celsius)}° / {degrees(gpu_celsius)}°{locale.temperature}`
        else "--"
    local clock = if gpu and gpu.clock_mhz then ` · {math.round(gpu.clock_mhz)} MHz` else ""
    return {
        name = "KEYBOARD",
        chip = `{cpu.cores} cores{clock}`,
        color = KEYBOARD_COLOR,
        rows = {
            row(icons.cpu, if cpu.name ~= "" then cpu.name else "CPU", percent(cpu.percent), fraction(cpu.percent)),
            row(icons.gpu, gpu and gpu.name or "GPU", percent(gpu and gpu.percent), fraction(gpu and gpu.percent)),
            row(icons.memory, "Memory", amount(memory.used, memory.total), share(memory.used, memory.total)),
            row(icons.temperature, "CPU / GPU", temperatures, math.max(cpu_celsius or 0, gpu_celsius or 0) / FULL_BAR_CELSIUS),
        },
    }
end

local pc: Machine = {
    name = "THIS PC",
    chip = "",
    color = PC_COLOR,
    rows = {
        row(icons.cpu, "CPU", "--", 0),
        row(icons.gpu, "GPU", "--", 0),
        row(icons.memory, "Memory", "--", 0),
        row(icons.vram, "VRAM", "--", 0),
    },
}
local this_keyboard = read_keyboard()

bridge.on_usage(function(usage)
    local gpu, vram = usage.gpu, usage.vram
    pc = {
        name = "THIS PC",
        chip = `{usage.cores} cores`,
        color = PC_COLOR,
        rows = {
            row(icons.cpu, usage.cpu.name, percent(usage.cpu.percent), fraction(usage.cpu.percent)),
            if gpu then row(icons.gpu, gpu.name, percent(gpu.percent), fraction(gpu.percent)) else row(icons.gpu, "GPU", "--", 0),
            row(icons.memory, "Memory", amount(usage.memory.used, usage.memory.total), share(usage.memory.used, usage.memory.total)),
            if vram then row(icons.vram, "VRAM", amount(vram.used, vram.total), share(vram.used, vram.total)) else row(icons.vram, "VRAM", "--", 0),
        },
    }
    script.redraw()
end)

script.every(1, function()
    this_keyboard = read_keyboard()
    script.redraw()
end)

local function bar(ui: Ui, filled: number, tint: Color, width: number, s: number)
    ui:stack({ w = width, h = 7 * s }, function()
        ui:rect({ w = width, h = 7 * s, radius = 4 * s, fill = TRACK })
        if filled > 0 then
            ui:rect({ w = width * filled, h = 7 * s, radius = 4 * s, fill = tint })
        end
    end)
end

local function draw_row(ui: Ui, item: Row, tint: Color, width: number, s: number)
    ui:column({ w = width, gap = 5 * s }, function()
        ui:row({ w = width, gap = 8 * s, align = "center" }, function()
            ui:path(item.icon, { w = 16 * s, h = 16 * s, viewbox = { size = 16 }, stroke = tint, stroke_width = 1.4 * s })
            ui:text(item.label, { w = width - (16 + 8 + 8 + VALUE_W) * s, font_size = 14 * s, color = LABEL })
            ui:text(item.value, { w = VALUE_W * s, font_size = 14 * s, align = "right" })
        end)
        bar(ui, item.fraction, tint, width, s)
    end)
end

local function draw_machine(ui: Ui, machine: Machine, width: number, s: number)
    ui:column({ w = width, gap = 10 * s }, function()
        ui:row({ w = width, justify = "between", align = "end" }, function()
            ui:text(machine.name, { font_size = 13 * s, color = machine.color })
            ui:text(machine.chip, { font_size = 12 * s, color = CHIP })
        end)
        for _, item in machine.rows do
            draw_row(ui, item, machine.color, width, s)
        end
    end)
end

script.on_draw(function(ui: Ui)
    local s = math.min(ui.size.x / DESIGN_W, ui.size.y / DESIGN_H)
    local column_w = (ui.size.x - (20 + 28 + 20) * s) / 2
    ui:row({ padding = { top = 16 * s, bottom = 16 * s, left = 20 * s, right = 20 * s }, gap = 28 * s, fill = CARD, stroke = EDGE, stroke_width = 1, radius = 16 * s }, function()
        draw_machine(ui, pc, column_w, s)
        draw_machine(ui, this_keyboard, column_w, s)
    end)
end)
