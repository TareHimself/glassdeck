import glassdeck;

[Inputs]
struct Inputs {
    float phase;
    float shimmer;
}

// The cloth's slope (xy) and height (z), smooth enough to work out at half size.
[Target] [Scale(0.5)] [Format("rgba16f")]
Sampler2D<half4> cloth;

static const float TAU = 6.2831853;
static const float AMPLITUDE = 0.32;
// How far apart the slope's samples are, in cloth units
static const float STEP = 0.004;

// A pleat across x: wide rounded crests and narrow creases between them.
float pleat(float x) {
    float s = sin(x);
    return s * (1.0 - 0.3 * s * s) + 0.12 * s * s;
}

// The cloth's height: diagonal pleats, bent and drifting slowly.
float height(float2 q, float t) {
    float2 r = float2(q.x * 0.8 + q.y * 0.6, q.y * 0.8 - q.x * 0.6);
    r.x += 0.55 * sin(r.y * 0.9 + t * 0.3) + 0.25 * sin(r.y * 1.9 - t * 0.2);
    float2 w = r + 0.35 * float2(sin(r.y * 1.3 + t * 0.25), sin(r.x * 1.1 - t * 0.2));
    float big = pleat(w.x * 3.0 + 0.6 * sin(w.y * 1.2 + t * 0.3));
    float slant = pleat(w.x * 1.9 + w.y * 1.2 + 0.5 * sin(w.y * 1.4 - t * 0.25));
    float fine = sin(w.x * 5.5 + 1.1 * sin(w.y * 1.6 + t * 0.1));
    float swell = sin(w.x * 0.9 - w.y * 0.7);
    return (0.42 * big + 0.28 * slant + 0.1 * fine + 0.2 * swell) * AMPLITUDE;
}

[Pass(0)] [Writes("cloth")]
half4 fold(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 q = float2((p.uv.x - 0.5) * aspect, p.uv.y - 0.5) * 3.0;
    float h = height(q, i.phase);
    float dx = (height(q + float2(STEP, 0.0), i.phase) - h) / STEP;
    float dy = (height(q + float2(0.0, STEP), i.phase) - h) / STEP;
    return half4(half(dx), half(dy), half(h), 1.0h);
}

// x^8 by squaring, for soft-box lobes without pow.
float sharpen(float x) {
    float x2 = x * x;
    float x4 = x2 * x2;
    return x4 * x4;
}

float lobe(float3 r, float3 toward) {
    return sharpen(saturate(dot(r, normalize(toward))));
}

// A studio of coloured soft boxes around the cloth, and one long white strip light.
half3 studio(float3 r) {
    // A dim room, lighter overhead, so even the creases keep some colour
    half3 c = lerp(half3(0.03h, 0.02h, 0.07h), half3(0.1h, 0.12h, 0.2h), half(saturate(r.y * 0.5 + 0.5)));
    c += half3(0.05h, 0.35h, 1.6h) * half(lobe(r, float3(-0.25, 0.1, 0.95)));
    c += half3(0.0h, 1.3h, 1.7h) * half(lobe(r, float3(0.5, -0.35, 0.8)));
    c += half3(2.6h, 1.3h, 0.12h) * half(lobe(r, float3(0.45, 0.4, 0.8)));
    c += half3(1.9h, 0.08h, 0.18h) * half(lobe(r, float3(-0.6, 0.3, 0.75)));
    c += half3(0.55h, 0.1h, 1.4h) * half(lobe(r, float3(-0.5, -0.55, 0.65)));
    // The strip: bright along a line across the sky, fading off its ends
    float across = dot(r, normalize(float3(0.7, -0.5, -0.5)));
    float along = dot(r, normalize(float3(0.55, 0.8, -0.2)));
    float strip = 1.0 / (1.0 + across * across * 900.0) * saturate(1.0 - along * along * 1.6);
    c += half3(1.2h, 1.5h, 1.9h) * half(strip);
    return c;
}

// The colours a thin film on the chrome shifts through as the angle changes.
half3 film(float facing, float thickness) {
    float3 bands = 0.5 + 0.5 * cos(TAU * (thickness * (0.45 + 0.55 * facing) + float3(0.0, 0.33, 0.67)));
    return half3(lerp(float3(0.9, 0.9, 0.9), 0.4 + 1.1 * bands, 0.6));
}

[Canvas]
half4 show(Pixel p, Inputs i) {
    half4 s = cloth.Sample(p.uv);
    float3 n = normalize(float3(-float(s.x), float(s.y), 1.0));
    float h = float(s.z);
    // Seen from a little below the middle, so the cloth leans away at the top
    float3 view = normalize(float3((p.uv.x - 0.5) * 0.35, (0.5 - p.uv.y) * 0.25 - 0.15, -1.0));
    float3 r = reflect(view, n);
    float facing = saturate(dot(n, -view));

    half3 c = studio(r);
    half3 tint = lerp(half3(1.0h), film(facing, 1.3 + 0.5 * sin(h * 6.0 + p.uv.x * 2.0)), half(i.shimmer * (0.3 + 0.7 * (1.0 - facing))));
    c *= tint;
    // Creases sit in shadow; crests catch the light
    c *= half(0.45 + 0.55 * smoothstep(-AMPLITUDE * 0.8, AMPLITUDE * 0.6, h));
    c = c / (half3(1.0h) + c * 0.7h);
    return half4(dither(c, p), 1);
}
