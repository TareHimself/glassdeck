local MAGENTA = color.hex("#ff3dd2")
local CYAN = color.hex("#3de0ff")
local WHITE = color.hex("#ffffff")

local GLOW = { { width = 22, alpha = 0.1 }, { width = 14, alpha = 0.22 }, { width = 8, alpha = 0.45 } }
local LINE_WIDTH = 3.5
local DASH_WIDTH = 5
local DASH_LENGTH = 70
local SPILL_WIDTH = 3
local SPILL_LENGTH = 200
local DASH_SPEED = 480
local RISE = 0.05
local FADE = 0.45
local SPILL_DELAY = 0.05
local SPILL_GROW = 0.12
local SPILL_LIFE = 0.55
local NEIGHBOUR_GAP = 0.25
local MARGIN = 14

type Edge = { kind: "edge", at: number, length: number, from: vector, along: vector, normal: vector }
type Corner = { kind: "corner", at: number, length: number, centre: vector, angle: number }
type Part = Edge | Corner
type Outline = { half: vector, radius: number, length: number, parts: { Part } }
type Span = { part: Part, from: number, to: number }
type Spill = { centre: vector, outline: Outline, start: number, delay: number, strength: number }

-- The outline runs clockwise from the top edge's left end: four edges, each followed by a quarter turn.
local function outline(size: vector, radius: number): Outline
    local r = math.clamp(radius, 0.5, math.min(size.x, size.y) / 2)
    local hx, hy = size.x / 2, size.y / 2
    local parts: { Part } = {}
    local at = 0
    local function edge(from: vector, along: vector, normal: vector, length: number)
        local part: Part = { kind = "edge", at = at, length = length, from = from, along = along, normal = normal }
        table.insert(parts, part)
        at += length
    end
    local function corner(centre: vector, angle: number)
        local part: Part = { kind = "corner", at = at, length = math.pi * r / 2, centre = centre, angle = angle }
        table.insert(parts, part)
        at += math.pi * r / 2
    end
    edge(vector.create(-hx + r, -hy), vector.create(1, 0), vector.create(0, -1), size.x - 2 * r)
    corner(vector.create(hx - r, -hy + r), -90)
    edge(vector.create(hx, -hy + r), vector.create(0, 1), vector.create(1, 0), size.y - 2 * r)
    corner(vector.create(hx - r, hy - r), 0)
    edge(vector.create(hx - r, hy), vector.create(-1, 0), vector.create(0, 1), size.x - 2 * r)
    corner(vector.create(-hx + r, hy - r), 90)
    edge(vector.create(-hx, hy - r), vector.create(0, -1), vector.create(-1, 0), size.y - 2 * r)
    corner(vector.create(-hx + r, -hy + r), 180)
    return { half = size / 2, radius = r, length = at, parts = parts }
end

-- `distance` into `part`, pushed `out` from the outline.
local function point(o: Outline, part: Part, distance: number, out: number): vector
    if part.kind == "edge" then
        return part.from + part.along * distance + part.normal * out
    end
    local angle = math.rad(part.angle) + distance / o.radius
    return part.centre + vector.create(math.cos(angle), math.sin(angle)) * (o.radius + out)
end

-- The corners' angles count from 3 o'clock, and path:arc counts from 12.
local function from_twelve(degrees: number): number
    return degrees + 90
end

-- The pieces of the outline from `from` to `to`, which can start before 0 or run past the end.
local function spans(o: Outline, from: number, to: number): { Span }
    local found: { Span } = {}
    local lap = math.floor(from / o.length) * o.length
    while lap < to do
        for _, part in o.parts do
            local first = math.max(from, lap + part.at)
            local last = math.min(to, lap + part.at + part.length)
            if last > first then
                table.insert(found, { part = part, from = first - lap - part.at, to = last - lap - part.at })
            end
        end
        lap += o.length
    end
    return found
end

local function follow(shape: Path, o: Outline, origin: vector, span: Span, out: number, forward: boolean)
    local part = span.part
    local first, last = if forward then span.from else span.to, if forward then span.to else span.from
    if part.kind == "edge" or o.radius + out <= 0 then
        shape:line(origin + point(o, part, last, out))
        return
    end
    local function turned(distance: number): number
        return from_twelve(part.angle + math.deg(distance / o.radius))
    end
    shape:arc(origin + part.centre, o.radius + out, turned(first), turned(last))
end

-- A band `width` wide along the outline from `from` to `to`, or all the way round with a hole.
local function band(o: Outline, from: number, to: number, width: number): Path
    local origin = o.half + vector.create(MARGIN, MARGIN)
    local whole = to - from >= o.length
    local along = spans(o, if whole then 0 else from, if whole then o.length else to)
    local first, last = along[1], along[#along]
    local shape = path.new():move(origin + point(o, first.part, first.from, width / 2))
    for _, span in along do
        follow(shape, o, origin, span, width / 2, true)
    end
    if whole then
        shape:close():move(origin + point(o, last.part, last.to, -width / 2))
    else
        shape:line(origin + point(o, last.part, last.to, -width / 2))
    end
    for i = #along, 1, -1 do
        follow(shape, o, origin, along[i], -width / 2, false)
    end
    return shape:close()
end

local rings: { [string]: Path } = {}

local function ring(o: Outline, width: number): Path
    local name = `{o.half.x},{o.half.y},{o.radius},{width}`
    local cached = rings[name]
    if cached then
        return cached
    end
    local made = band(o, 0, o.length, width)
    rings[name] = made
    return made
end

local function neon(alpha: number): Gradient
    return color.linear({ color.alpha(MAGENTA, alpha), color.alpha(CYAN, alpha) }, 135)
end

local function draw(ui: Ui, shape: Path, o: Outline, centre: vector, fill: Paint)
    ui:path(shape, { offset = centre, pivot = 0.5, size = o.half * 2 + vector.create(2 * MARGIN, 2 * MARGIN), fill = fill })
end

local function gap_between(a: Key, b: Key): number
    local apart = vector.abs(a.center - b.center) - (a.size + b.size) / 2
    return vector.magnitude(vector.max(apart, vector.zero))
end

local function reach(from: Key, to: vector): number
    local outside = vector.max(vector.abs(to - from.center) - from.size / 2, vector.zero)
    return vector.magnitude(outside) / from.size.y
end

local function facing(o: Outline, centre: vector, toward: vector): number
    local best, nearest = math.huge, 0
    for _, part in o.parts do
        for i = 0, 5 do
            local distance = part.length * i / 6
            local apart = vector.magnitude(centre + point(o, part, distance, 0) - toward)
            if apart < best then
                best, nearest = apart, part.at + distance
            end
        end
    end
    return nearest
end

local spills: { [number]: { Spill } } = {}

local function spills_for(index: number): { Spill }
    local cached = spills[index]
    if cached then
        return cached
    end
    local pressed = script.keys[index]
    local found: { Spill } = {}
    for _, key in script.keys do
        if key.index ~= index and gap_between(pressed, key) < pressed.size.y * NEIGHBOUR_GAP then
            local apart = reach(pressed, key.center)
            local shape = outline(key.size, key.radius)
            table.insert(found, {
                centre = key.center,
                outline = shape,
                start = facing(shape, key.center, pressed.center),
                delay = SPILL_DELAY * apart,
                strength = math.clamp(1.95 - 2 * apart, 0.25, 0.75),
            })
        end
    end
    spills[index] = found
    return found
end

script.on_draw_press(function(ui, press)
    local released = press.released
    local light = math.min(press.age / RISE, 1) * (if released then math.max(1 - released / FADE, 0) else 1)
    local last_spill = 0
    for _, spill in spills_for(press.key.index) do
        last_spill = math.max(last_spill, spill.delay + SPILL_LIFE)
        local t = press.age - spill.delay
        if t > 0 and t < SPILL_LIFE then
            local length = SPILL_LENGTH * spill.strength * math.min(t / SPILL_GROW, 1)
            local middle = spill.start + DASH_SPEED * t
            local shape = band(spill.outline, middle - length / 2, middle + length / 2, SPILL_WIDTH)
            draw(ui, shape, spill.outline, spill.centre - press.area.offset, neon(spill.strength * (1 - t / SPILL_LIFE)))
        end
    end
    if released and released >= FADE and press.age >= last_spill then
        press.done()
        return
    end
    if light > 0 then
        local key = outline(press.key.size, press.key.radius)
        for _, glow in GLOW do
            draw(ui, ring(key, glow.width), key, press.key.center, neon(glow.alpha * light))
        end
        draw(ui, ring(key, LINE_WIDTH), key, press.key.center, neon(light))
        local head = DASH_SPEED * press.age
        draw(ui, band(key, head - DASH_LENGTH, head, DASH_WIDTH), key, press.key.center, color.alpha(WHITE, light))
    end
end)
