-- Every script can use these. For noise, use Luau's own `math.noise(x, y, z)`, which is Perlin noise from -1
-- to 1 and the same on every machine.

-- Writes numbers for people to read.
declare format: {
    -- Writes a number of bytes the way Windows does, with 1024 bytes to a KB, as in "512 KB" or "3.2 GB".
    bytes: (n: number) -> string,
    -- Writes seconds as "4:09", or as "1:05:03" from an hour up.
    duration: (seconds: number) -> string,
    -- Writes a number as a percentage, so 42.4 becomes "42%".
    percent: (n: number) -> string,
}

-- Your PC's regional settings, in every script. If they change in Windows, running scripts get the new
-- values. Until the keyboard has been connected to your PC, it uses `"en"`, a 24-hour clock, `"C"` and `"."`.
declare locale: {
    -- The PC's language, such as `"en-GB"`.
    language: string,
    -- Whether the PC uses a 24-hour clock.
    hour24: boolean,
    -- Whether the PC shows temperatures in Celsius (`"C"`) or Fahrenheit (`"F"`). `system.temperatures`
    -- is always in °C.
    temperature: "C" | "F",
    -- What separates a number's whole part from its fraction.
    decimal: string,
}

-- Curves for animation. Each takes `t` from 0 to 1, clamped to that range, and returns 0 to 1. `out_back` and
-- `out_elastic` go past 1 on the way.
declare ease: {
    -- Returns `t` unchanged.
    linear: (t: number) -> number,
    -- Starts slow and ends fast.
    in_cubic: (t: number) -> number,
    -- Starts fast and ends slow.
    out_cubic: (t: number) -> number,
    -- Starts slow and ends slow.
    in_out_cubic: (t: number) -> number,
    -- Goes a little past 1, then settles back.
    out_back: (t: number) -> number,
    -- Goes past 1 and wobbles before it settles.
    out_elastic: (t: number) -> number,
}
