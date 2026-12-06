-- Colours, in every script but `bridge.luau`. Wherever a colour goes, give a `Color`. To use a hex
-- string, read it with `color.hex`.

-- A colour in sRGB, from 0 to 1, with r, g, b and a in a vector's `x`, `y`, `z` and `w`.
-- `vector.lerp(a, b, t)` mixes two colours.
export type Color = vector

-- Colours spread evenly across a shape's box. A linear gradient runs at an angle, as in CSS, where 0 points
-- up, 90 points right, and 180, the default, points down. A radial gradient spreads from the box's centre out
-- to its corners.
export type Gradient = { kind: "linear", colors: { Color }, angle: number } | { kind: "radial", colors: { Color } }

-- Makes colours, and gradients to fill shapes with.
declare color: {
    -- Reads a hex colour, written as `"#rgb"`, `"#rrggbb"` or `"#rrggbbaa"`.
    hex: (text: string) -> Color,
    -- Makes a colour from `r`, `g`, `b` and `a`, 0 to 255 each. `a` (alpha) defaults to 255.
    rgb: (r: number, g: number, b: number, a: number?) -> Color,
    -- Makes a colour from hue in degrees, with saturation and value from 0 to 1. `a` (alpha) defaults
    -- to 1.
    hsv: (h: number, s: number, v: number, a: number?) -> Color,
    -- The same colour with alpha `a`, from 0 to 1.
    alpha: (c: Color, a: number) -> Color,
    -- Writes the colour as `"#rrggbbaa"`, to print or store.
    to_hex: (c: Color) -> string,
    -- A gradient of two colours or more, at an angle. The default, 180, runs from top to bottom.
    linear: (colors: { Color }, angle: number?) -> Gradient,
    -- A gradient of two colours or more, spread from the box's centre out to its corners.
    radial: (colors: { Color }) -> Gradient,
}
