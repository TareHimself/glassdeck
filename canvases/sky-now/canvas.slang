import glassdeck;

[Inputs]
struct Inputs {
    float height; float across;
    float cloud; float wet;
}

// How thick the cloud is over each spot; soft, so a quarter size is plenty.
[Target] [Scale(0.25)] [Format("rgba16f")]
Sampler2D<half4> clouds;

static const int OCTAVES = 3;

// Dave Hoskins' hash: no sin, which is slow on this GPU.
float hash(float2 q) {
    float3 p3 = frac(float3(q.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float noise(float2 q) {
    float2 cell = floor(q);
    float2 f = frac(q);
    float2 u = f * f * (3.0 - 2.0 * f);
    float a = hash(cell), b = hash(cell + float2(1, 0)), c = hash(cell + float2(0, 1)), d = hash(cell + float2(1, 1));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

[Pass(0)] [Writes("clouds")]
half4 cover(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    // Flattened toward the horizon, drifting slowly sideways.
    float2 q = float2(p.uv.x * aspect, p.uv.y * 1.8) * 2.2 + float2(frame.time * 0.012, 0.0);
    float sum = 0.0;
    float weight = 0.5;
    for (int k = 0; k < OCTAVES; k++) {
        sum += noise(q) * weight;
        q = q * 2.03 + float2(5.2, 1.3);
        weight *= 0.5;
    }
    float thick = smoothstep(0.62 - 0.4 * i.cloud, 0.86 - 0.3 * i.cloud, sum / 0.875);
    return half4(half(thick * saturate(i.cloud * 3.0)), 0.0h, 0.0h, 1.0h);
}

// Four colours down the sky, top to horizon, at 0, 48%, 82% and 100%.
half3 down(half3 top, half3 upper, half3 lower, half3 horizon, float y) {
    if (y < 0.48) return lerp(top, upper, half(y / 0.48));
    if (y < 0.82) return lerp(upper, lower, half((y - 0.48) / 0.34));
    return lerp(lower, horizon, half((y - 0.82) / 0.18));
}

[Canvas]
half4 sky(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float y = p.uv.y;
    float e = i.height;

    half3 night = down(half3(0.012h, 0.02h, 0.06h), half3(0.03h, 0.045h, 0.12h), half3(0.06h, 0.07h, 0.18h), half3(0.1h, 0.1h, 0.24h), y);
    half3 dusk = down(half3(0.14h, 0.19h, 0.37h), half3(0.48h, 0.37h, 0.65h), half3(0.94h, 0.6h, 0.43h), half3(1.0h, 0.82h, 0.63h), y);
    half3 day = down(half3(0.16h, 0.39h, 0.78h), half3(0.3h, 0.56h, 0.88h), half3(0.55h, 0.76h, 0.95h), half3(0.75h, 0.88h, 0.97h), y);
    float toDay = smoothstep(0.1, 0.45, e);
    float toNight = smoothstep(0.02, -0.28, e);
    half3 c = lerp(lerp(dusk, day, half(toDay)), night, half(toNight));

    float2 q = float2(p.uv.x * aspect, y);
    float2 sunAt = float2(aspect * lerp(0.12, 0.88, i.across), 1.04 - 0.85 * e);
    half golden = half(1.0 - toDay * 0.7);
    half up = half(smoothstep(-0.12, 0.02, e));
    c += half3(1.0h, 0.81h, 0.54h) * bump(q, sunAt, 0.4) * 0.4h * golden * up;
    c = lerp(c, half3(1.0h, 0.95h, 0.85h), half(smoothstep(0.045, 0.035, length(q - sunAt))) * up);

    half thick = clouds.Sample(p.uv).r;

    // Stars come out as the sky darkens, where no cloud covers them.
    float2 cell = floor(q * 120.0);
    float twinkle = step(0.985, hash(cell)) * smoothstep(0.35, 0.0, length(frac(q * 120.0) - 0.5));
    c += half3(0.9h) * half(twinkle * toNight * (1.0 - y * 0.6)) * (1.0h - thick);

    // Clouds lit by the sky around them, greyer and darker in the rain.
    half3 grey = half3(0.62h, 0.64h, 0.68h) * half(lerp(0.25, 1.0, 1.0 - toNight));
    half3 sunlit = lerp(c * 1.25h + half3(0.08h), half3(0.95h, 0.96h, 0.98h), half(toDay * 0.6));
    half3 lit = lerp(sunlit, grey, half(i.wet * 0.8));
    c = lerp(c, lit, thick * 0.85h);
    c *= half(1.0 - 0.3 * i.wet);
    return half4(dither(c, p), 1);
}
