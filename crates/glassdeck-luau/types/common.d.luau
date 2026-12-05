-- Shared by keyboard.luau and host.luau. Load this plus the file for the half you're editing.

-- A file in this package: script.resources.icons.rain for assets/<half>/icons/rain.svg.
declare extern type Resource with
    -- the file's bytes
    function read(self): string
end

-- A sprite: script.resources.run for assets/<half>/run.sprite.json and its parts, for sprite.auto or sprite.manual.
declare extern type SpriteResource with
    -- the .sprite.json's bytes
    function read(self): string
end

-- The machine this script runs on: the PC in host.luau, the keyboard in keyboard.luau. Sizes are in
-- bytes (format.bytes writes them for people). What a machine doesn't report is nil or empty.
declare system: {
    -- usage since the last call, 0 to 100; the first call gives 0. cores counts logical cores
    cpu: () -> { name: string, cores: number, percent: number, per_core: { number } },
    -- in bytes; percent is how much is used, 0 to 100
    memory: () -> { used: number, available: number, total: number, percent: number },
    -- seconds since the machine started
    uptime: () -> number,
    -- each mounted disk, named by where it's mounted: "C:" or "/"
    disks: () -> { { name: string, used: number, total: number } },
    -- bytes a second, all network interfaces together, since the last call
    network: () -> { down: number, up: number },
    -- the PC's GPU with the most memory of its own; on the keyboard, the GPU's name, load and clock
    gpu: () -> { name: string?, percent: number?, clock_mhz: number?, memory_used: number?, memory_total: number? }?,
    -- nil without a battery
    battery: () -> { percent: number, charging: boolean, minutes_left: number? }?,
    -- in °C; Windows only reports them to administrators, so it's empty there
    temperatures: () -> { { name: string, celsius: number } },
    -- name is the machine's network name
    info: () -> { os: string, version: string, name: string },
}

-- Colours spread evenly across a shape's box: linear at an angle as in CSS (0 is to the top, 90 to the
-- right; 180 by default), radial from the box's centre out to its corners.
export type Gradient = { kind: "linear", colors: { vector }, angle: number } | { kind: "radial", colors: { vector } }

-- What fills a shape: a hex string, a colour, or a gradient.
export type Paint = string | vector | Gradient

-- Colours as vectors, and gradients to fill shapes with
declare color: {
    -- "#rgb", "#rrggbb" or "#rrggbbaa"
    hex: (text: string) -> vector,
    -- 0 to 255 each; alpha defaults to 255
    rgb: (r: number, g: number, b: number, a: number?) -> vector,
    -- hue in degrees, saturation and value 0 to 1; alpha defaults to 1
    hsv: (h: number, s: number, v: number, a: number?) -> vector,
    -- two colours or more, spread at an angle; 180 by default, top to bottom
    linear: (colors: { string | vector }, angle: number?) -> Gradient,
    -- two colours or more, spread from the box's centre out to its corners
    radial: (colors: { string | vector }) -> Gradient,
}
