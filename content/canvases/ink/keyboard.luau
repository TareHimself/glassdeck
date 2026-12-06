-- Keeps the newest key presses and hands them to the shader, which pushes dye out from under each key.

local SLOTS = 8
-- How long a press stays in the list after its key comes up.
local KEEP_AFTER_UP = 1

type Press = { key: number, at: vector, since: number, up: number? }

local presses: { Press } = {}
local now = 0

script.on_key(function(key, down)
    if down then
        table.insert(presses, 1, { key = key.index, at = key.center, since = now })
        if #presses > SLOTS then
            table.remove(presses)
        end
        return
    end
    for _, press in presses do
        if press.key == key.index and press.up == nil then
            press.up = now
        end
    end
end)

local xs = table.create(SLOTS, 0)
local ys = table.create(SLOTS, 0)
local ages = table.create(SLOTS, 0)
local held = table.create(SLOTS, 0)

script.on_frame(function(frame)
    now = frame.time
    for n = #presses, 1, -1 do
        local up = presses[n].up
        if up and now - up > KEEP_AFTER_UP then
            table.remove(presses, n)
        end
    end
    for n = 1, SLOTS do
        local press = presses[n]
        -- An empty slot sits far off the panel, where it pushes nothing.
        xs[n] = if press then press.at.x else -10000
        ys[n] = if press then press.at.y else -10000
        ages[n] = if press then now - press.since else 1000
        held[n] = if press and press.up == nil then 1 else 0
    end
    inputs.pressX = xs
    inputs.pressY = ys
    inputs.pressAge = ages
    inputs.pressHeld = held
end)
