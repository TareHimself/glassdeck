-- What every `keyboard.luau` gets, in a widget, a key effect or a background. Each kind adds its own
-- callbacks to `script`.

-- The part of `script` every `keyboard.luau` has.
declare extern type Keyboard extends OptionsEvent with
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now.
    -- A script can have up to 64 timers.
    every: (seconds: number, callback: () -> ()) -> ()
end

-- Wanders around `centre` by up to `amount`. `x` follows `sin(t * speed.x + phase.x)` and `y` follows
-- `cos(t * speed.y + phase.y)`.
declare function drift(t: number, centre: vector, amount: vector, speed: vector, phase: vector?): vector

-- Messages from `host.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard
