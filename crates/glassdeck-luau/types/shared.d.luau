-- Every script can use these, on the keyboard and on the host. For noise, use Luau's own `math.noise(x, y, z)`: it's Perlin
-- noise from -1 to 1, the same on every machine.

-- Writes numbers for people to read.
declare format: {
    -- Writes a number of bytes, at 1024 per step, with Windows' labels: "980 B", "512 KB", "3.2 GB".
    bytes: (n: number) -> string,
    -- Writes seconds as "4:09", or as "1:05:03" from an hour up.
    duration: (seconds: number) -> string,
    -- Writes a number as a percentage: 42.4 gives "42%".
    percent: (n: number) -> string,
}

-- The PC user's regional settings, on the keyboard and on the host. A running script sees a change. A keyboard that has
-- never been connected uses `"en"`, a 24-hour clock, `"C"` and `"."`.
declare locale: {
    -- The user's language, such as `"en-GB"`.
    language: string,
    -- Whether the user has a 24-hour clock.
    hour24: boolean,
    -- Whether the user reads temperatures in Celsius (`"C"`) or Fahrenheit (`"F"`). `system.temperatures`
    -- is always in °C.
    temperature: "C" | "F",
    -- What separates a number's whole part from its fraction.
    decimal: string,
}

-- Curves for animation. Each takes `t` from 0 to 1 (kept in that range) and gives 0 to 1. `out_back` and
-- `out_elastic` go past 1 on the way.
declare ease: {
    -- Gives `t` as it is.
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
