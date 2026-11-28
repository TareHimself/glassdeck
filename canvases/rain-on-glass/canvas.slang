import glassdeck;

[Inputs]
struct Inputs {
    float rain;
}

static const int LIGHTS = 9;
static const float STILL_ROWS = 14.0;
static const float RUNNING_COLUMNS = 7.0;
static const float TRAIL_ROWS = 70.0;

// Dave Hoskins' hash: no sin, which is slow on this GPU.
float hash(float2 q) {
    float3 p3 = frac(float3(q.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

// The street at dusk, out of focus behind the glass: a sky to warm light, and blurred lamps low down.
half3 behind(float2 uv, float aspect) {
    float t = saturate(uv.y * 0.85 + uv.x * 0.25);
    half3 c = t < 0.55
        ? lerp(half3(0.106h, 0.165h, 0.235h), half3(0.227h, 0.31h, 0.4h), half(t / 0.55))
        : lerp(half3(0.227h, 0.31h, 0.4h), half3(0.95h, 0.7h, 0.42h), half((t - 0.55) / 0.45));
    float2 q = float2(uv.x * aspect, uv.y);
    for (int k = 0; k < LIGHTS; k++) {
        float n = float(k);
        float2 at = float2(aspect * hash(float2(n, 1.7)), 0.55 + 0.4 * hash(float2(n, 5.3)));
        half3 lamp = lerp(half3(1.0h, 0.78h, 0.45h), half3(1.0h, 0.55h, 0.35h), half(hash(float2(n, 9.1))));
        c += lamp * bump(q, at, 0.05 + 0.07 * hash(float2(n, 3.3))) * 0.35h;
    }
    return c;
}

// One drop's outline and slope: mask is 1 inside, slope points from its middle to its edge.
struct Drop {
    float mask;
    float2 slope;
};

Drop round(float2 offset, float radius) {
    Drop d;
    float r = length(offset);
    d.mask = smoothstep(radius, radius * 0.7, r);
    d.slope = offset / radius;
    return d;
}

Drop stronger(Drop a, Drop b) {
    return b.mask > a.mask ? b : a;
}

// Drops resting on the glass, each coming and going on its own slow cycle; more of them in harder rain.
Drop resting(float2 q, float t, float rain) {
    float2 cell = floor(q * STILL_ROWS);
    float2 inCell = frac(q * STILL_ROWS) - 0.5;
    float seed = hash(cell);
    float life = frac(t * (0.03 + 0.04 * hash(cell + 11.0)) + seed);
    float here = step(life, 0.25 + 0.7 * rain) * step(hash(cell + 5.0), 0.3 + 0.7 * rain);
    float2 centre = (float2(hash(cell + 7.0), hash(cell + 13.0)) - 0.5) * 0.5;
    float radius = (0.1 + 0.22 * hash(cell + 3.0)) * here;
    return round(inCell - centre, max(radius, 1e-3));
}

// Drops running down the glass, wobbling side to side, leaving a trail of beads behind them.
Drop running(float2 q, float t, float rain) {
    float column = floor(q.x * RUNNING_COLUMNS);
    float seed = hash(float2(column, 2.0));
    float active = step(seed, 0.2 + 0.8 * rain);
    float width = 1.0 / RUNNING_COLUMNS;
    float y = frac(t * (0.05 + 0.08 * hash(float2(column, 4.0))) + seed);
    float x = (column + 0.5 + 0.25 * sin(q.y * 18.0 + seed * 40.0)) * width;
    float radius = 0.02 + 0.01 * hash(float2(column, 6.0));
    float2 offset = float2(q.x - x, (q.y - y) * 0.75);
    Drop d = round(offset, radius);

    float behindIt = y - q.y;
    float row = floor(q.y * TRAIL_ROWS);
    float bead = step(hash(float2(column, row)), 0.45) * step(0.0, behindIt) * saturate(1.0 - behindIt * 3.0);
    float2 beadAt = float2(x + (hash(float2(row, column)) - 0.5) * radius, (row + 0.5) / TRAIL_ROWS);
    Drop trail = round(q - beadAt, max(radius * 0.35 * bead, 1e-3));

    d = stronger(d, trail);
    d.mask *= active;
    return d;
}

[Canvas]
half4 glass(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 q = float2(p.uv.x * aspect, p.uv.y);
    float t = frame.time;

    Drop d = stronger(resting(q, t, i.rain), running(q, t, i.rain));

    // The glass is misted: the view through it is dimmer and flatter, except through the drops.
    half3 misted = lerp(behind(p.uv, aspect), half3(0.45h, 0.5h, 0.58h), 0.18h + 0.12h * half(i.rain));
    // A drop is a little lens: it shows the view flipped, sharper and brighter.
    float2 through = clamp(p.uv - d.slope * float2(0.05 / aspect, 0.08), 0.0, 1.0);
    half3 lensed = behind(through, aspect) * 1.15h;
    float rim = smoothstep(0.55, 1.0, length(d.slope));
    float glint = saturate(1.0 - length(d.slope - float2(-0.35, -0.4)) * 3.0);
    lensed += half3(0.18h) * half(rim * 0.6 + glint * glint);
    lensed *= half(1.0 - 0.35 * rim * step(0.0, d.slope.y));

    half3 c = lerp(misted, lensed, half(d.mask));
    return half4(dither(c, p), 1);
}
