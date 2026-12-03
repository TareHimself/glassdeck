-- Every script gets these, in either half. For noise, Luau's own math.noise(x, y, z) is Perlin noise
-- from -1 to 1, the same on every machine.

-- Numbers written for people
declare format: {
    -- 1024 per step, with Windows' labels: "980 B", "512 KB", "3.2 GB"
    bytes: (n: number) -> string,
    -- "4:09", or "1:05:03" from an hour
    duration: (seconds: number) -> string,
    -- 42.4 -> "42%"
    percent: (n: number) -> string,
}

-- The PC user's regional settings, in either half. A running script sees a change. A keyboard that has
-- never been connected uses "en", a 24-hour clock, "C" and ".".
declare locale: {
    -- such as "en-GB"
    language: string,
    hour24: boolean,
    temperature: "C" | "F",
    -- what separates a number's whole part from its fraction
    decimal: string,
}

-- Curves for animation: t from 0 to 1 (kept in that range) gives 0 to 1; out_back and out_elastic go past 1 on the way
declare ease: {
    linear: (t: number) -> number,
    in_cubic: (t: number) -> number,
    out_cubic: (t: number) -> number,
    in_out_cubic: (t: number) -> number,
    out_back: (t: number) -> number,
    out_elastic: (t: number) -> number,
}
