-- Colours, in every script but bridge.luau. Wherever a colour goes, give a Color; hex strings are
-- read by color.hex.

-- sRGB from 0 to 1, as r, g, b, a in a vector's x, y, z and w. vector.lerp(a, b, t) mixes two
export type Color = vector

-- Colours spread evenly across a shape's box: linear at an angle as in CSS (0 is to the top, 90 to the
-- right; 180 by default), radial from the box's centre out to its corners.
export type Gradient = { kind: "linear", colors: { Color }, angle: number } | { kind: "radial", colors: { Color } }

-- Colours, and gradients to fill shapes with
declare color: {
    -- "#rgb", "#rrggbb" or "#rrggbbaa"
    hex: (text: string) -> Color,
    -- 0 to 255 each; alpha defaults to 255
    rgb: (r: number, g: number, b: number, a: number?) -> Color,
    -- hue in degrees, saturation and value 0 to 1; alpha defaults to 1
    hsv: (h: number, s: number, v: number, a: number?) -> Color,
    -- the same colour with alpha a, 0 to 1
    alpha: (c: Color, a: number) -> Color,
    -- "#rrggbbaa", to print or store
    to_hex: (c: Color) -> string,
    -- two colours or more, spread at an angle; 180 by default, top to bottom
    linear: (colors: { Color }, angle: number?) -> Gradient,
    -- two colours or more, spread from the box's centre out to its corners
    radial: (colors: { Color }) -> Gradient,
}
