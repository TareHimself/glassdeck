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

-- Colours spread evenly across a shape's box: linear at an angle as in CSS (0 is to the top, 90 to the
-- right; 180 by default), radial from the box's centre out to its corners.
export type Gradient = { kind: "linear", colors: { vector }, angle: number } | { kind: "radial", colors: { vector } }

-- What fills a shape: a hex string, a colour, or a gradient.
export type Paint = string | vector | Gradient

declare color: {
    -- "#rgb", "#rrggbb" or "#rrggbbaa"
    hex: (text: string) -> vector,
    -- 0 to 255 each; alpha defaults to 255
    rgb: (r: number, g: number, b: number, a: number?) -> vector,
    -- hue in degrees, saturation and value 0 to 1; alpha defaults to 1
    hsv: (h: number, s: number, v: number, a: number?) -> vector,
    linear: (colors: { string | vector }, angle: number?) -> Gradient,
    radial: (colors: { string | vector }) -> Gradient,
}
