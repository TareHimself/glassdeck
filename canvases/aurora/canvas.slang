import glassdeck;

[Inputs]
struct Inputs {
    float bass; float mid; float treble;
    float phase;
}

// The curtains alone, soft enough to draw at half size.
[Target] [Scale(0.5)] [Format("rgba16f")]
Sampler2D<half4> curtains;

static const int LAYERS = 3;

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

[Pass(0)] [Writes("curtains")]
half4 glow(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float x = p.uv.x * aspect;
    float up = 1.0 - p.uv.y;

    const half3 green = half3(0.31h, 1.0h, 0.70h);
    const half3 violet = half3(0.47h, 0.35h, 1.0h);
    half3 c = half3(0.0h);
    for (int k = 0; k < LAYERS; k++) {
        float n = float(k);
        // Each curtain's lower edge wanders along a slow noise line.
        float edge = 0.16 + 0.12 * n + 0.22 * (noise(float2(x * (0.7 + 0.25 * n) + n * 3.7, i.phase * 0.18 + n * 1.3)) - 0.5);
        float above = up - edge;
        float height = 0.28 + 0.1 * n + 0.3 * i.mid;
        float body = above > 0.0 ? saturate(1.0 - above / height) : saturate(1.0 + above * 30.0);
        body *= body;
        // Fine vertical rays that shimmer with the treble.
        float rays = 0.25 + 0.75 * noise(float2(x * (11.0 + 3.0 * n) + n * 9.1, i.phase * (0.35 + 0.6 * i.treble)));
        half3 tint = lerp(green, violet, half(saturate(n * 0.4 + above * 0.9 + 0.5 * (x / aspect - 0.45))));
        float level = 1.1 - 0.15 * n + 0.9 * i.bass;
        c += tint * half(body * rays * level * 0.75);
    }
    return half4(c, 1.0h);
}

[Canvas]
half4 show(Pixel p, Inputs i) {
    half3 sky = lerp(half3(0.012h, 0.027h, 0.071h), half3(0.043h, 0.086h, 0.22h), half(p.uv.y));
    half3 c = sky + curtains.Sample(p.uv).rgb;
    c = c / (half3(1.0h) + c * 0.6h);
    return half4(dither(c, p), 1);
}
