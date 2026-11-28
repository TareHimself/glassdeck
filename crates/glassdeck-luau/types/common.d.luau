-- Shared by keyboard.luau and host.luau. Load this plus the file for the half you're editing.

-- A file in this package: script.resources.icons.rain for assets/<half>/icons/rain.svg, or
-- script.resource("icons/rain.svg") for a path built while running, which fails if the file isn't there.
declare extern type Resource with
    -- the file's bytes
    function read(self): string
end

-- The machine this script runs on: the PC in host.luau, the keyboard in keyboard.luau.
declare system: {
    -- all cores together, since the last call; the first call gives 0
    cpu_percent: () -> number,
    memory_percent: () -> number,
    -- the hottest sensor in °C (on the keyboard, its chip); nil where none is reported, as on Windows
    temperature: () -> number?,
}
