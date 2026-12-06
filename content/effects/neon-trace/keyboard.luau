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
local STEP = 4

type Outline = { half: vector, radius: number, straight: vector, length: number }
type Spill = { centre: vector, outline: Outline, start: number, delay: number, strength: number }

local function outline(size: vector, radius: number): Outline
    local r = math.clamp(radius, 0.5, math.min(size.x, size.y) / 2)
    local straight = vector.create(size.x - 2 * r, size.y - 2 * r)
    return { half = size / 2, radius = r, straight = straight, length = 2 * (straight.x + straight.y) + 2 * math.pi * r }
end

local function corner(centre: vector, r: number, degrees: number): (vector, vector)
    local angle = math.rad(degrees)
    local normal = vector.create(math.cos(angle), math.sin(angle))
    return centre + normal * r, normal
end

-- A point on the outline and the outward direction there, `distance` clockwise from the top edge's left end.
local function at(o: Outline, distance: number): (vector, vector)
    local hx, hy, r = o.half.x, o.half.y, o.radius
    local sx, sy = o.straight.x, o.straight.y
    local quarter = math.pi * r / 2
    local s = distance % o.length
    if s < sx then
        return vector.create(-hx + r + s, -hy), vector.create(0, -1)
    end
    s -= sx
    if s < quarter then
        return corner(vector.create(hx - r, -hy + r), r, -90 + math.deg(s / r))
    end
    s -= quarter
    if s < sy then
        return vector.create(hx, -hy + r + s), vector.create(1, 0)
    end
    s -= sy
    if s < quarter then
        return corner(vector.create(hx - r, hy - r), r, math.deg(s / r))
    end
    s -= quarter
    if s < sx then
        return vector.create(hx - r - s, hy), vector.create(0, 1)
    end
    s -= sx
    if s < quarter then
        return corner(vector.create(-hx + r, hy - r), r, 90 + math.deg(s / r))
    end
    s -= quarter
    if s < sy then
        return vector.create(-hx, hy - r - s), vector.create(-1, 0)
    end
    s -= sy
    return corner(vector.create(-hx + r, -hy + r), r, 180 + math.deg(s / r))
end

local function band(o: Outline, from: number, to: number, width: number): Path
    local centre = o.half + vector.create(MARGIN, MARGIN)
    local steps = math.max(2, math.ceil((to - from) / STEP))
    local outer, inner = {}, {}
    for i = 0, steps do
        local point, normal = at(o, from + (to - from) * i / steps)
        outer[i + 1] = centre + point + normal * (width / 2)
        inner[i + 1] = centre + point - normal * (width / 2)
    end
    local shape = path.new():move(outer[1])
    for i = 2, #outer do
        shape:line(outer[i])
    end
    if to - from >= o.length then
        shape:close():move(inner[#inner])
    end
    for i = #inner, 1, -1 do
        shape:line(inner[i])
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
    for i = 0, 47 do
        local distance = o.length * i / 48
        local apart = vector.magnitude(centre + at(o, distance) - toward)
        if apart < best then
            best, nearest = apart, distance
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
