import glassdeck;

// How high the surface is now (r) and was a frame ago (g); ripples spread from one frame to the next.
[Target] [Feedback] [Scale(0.25)] [Format("rgba16f")]
Sampler2D<half4> surface;

static const int STIRRERS = 4;
static const float SURFACE_SCALE = 0.25;
// Ripples lose a little each frame, so they fade rather than build up forever.
static const float DAMPING = 0.986;

// The slow swell under the ripples, from a few broad waves.
float swell(float2 q, float t) {
    return 0.5 * sin(q.x * 2.1 + t * 0.31) * sin(q.y * 2.7 - t * 0.23) + 0.3 * sin((q.x - q.y) * 1.6 + t * 0.17);
}

[Pass(0)] [Writes("surface")]
half4 ripple(Pixel p) {
    float2 texel = 1.0 / frame.resolution;
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 q = float2(p.uv.x * aspect, p.uv.y);
    float t = frame.time;

    float before = surface.Sample(p.uv).r;
    float earlier = surface.Sample(p.uv).g;
    float around = surface.Sample(p.uv + float2(texel.x, 0)).r + surface.Sample(p.uv - float2(texel.x, 0)).r
        + surface.Sample(p.uv + float2(0, texel.y)).r + surface.Sample(p.uv - float2(0, texel.y)).r;
    float next = (around * 0.5 - earlier) * DAMPING;

    // Unseen stirrers gliding under the surface push it up as they pass.
    for (int k = 0; k < STIRRERS; k++) {
        float n = float(k);
        float2 at = float2(aspect * (0.5 + 0.4 * sin(t * (0.27 + 0.06 * n) + n * 2.1)), 0.5 + 0.38 * sin(t * (0.21 + 0.05 * n) + n * 1.3));
        next += float(bump(q, at, 0.035)) * 0.35;
    }
    return half4(half(next), half(before), 0.0h, 1.0h);
}

// A studio around the metal: a bright ceiling with soft lights, a dark floor.
half3 studio(float3 r) {
    half3 floor = half3(0.12h, 0.13h, 0.17h);
    half3 ceiling = half3(0.82h, 0.85h, 0.91h);
    half3 c = lerp(floor, ceiling, half(smoothstep(-0.45, 0.6, r.y + 0.15 * sin(r.x * 3.0))));
    float light = saturate(1.0 - length(r.xy - float2(-0.35, 0.55)) * 2.2);
    float rim = saturate(1.0 - length(r.xy - float2(0.6, 0.15)) * 3.0);
    c += half3(0.96h, 0.97h, 1.0h) * half(light * light * 1.2 + rim * rim * 0.6);
    return c;
}

[Canvas]
half4 show(Pixel p) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 texel = 1.0 / (frame.resolution * SURFACE_SCALE);
    float t = frame.time;
    float2 dx = float2(texel.x, 0), dy = float2(0, texel.y);
    float2 sx = float2(texel.x * aspect, 0), sy = float2(0, texel.y);
    float2 q = float2(p.uv.x * aspect, p.uv.y);

    // The slope of swell and ripples together gives the surface's tilt at this pixel.
    float rippleX = surface.Sample(p.uv + dx).r - surface.Sample(p.uv - dx).r;
    float rippleY = surface.Sample(p.uv + dy).r - surface.Sample(p.uv - dy).r;
    float swellX = swell(q + sx, t) - swell(q - sx, t);
    float swellY = swell(q + sy, t) - swell(q - sy, t);
    float3 n = normalize(float3(-(rippleX * 0.9 + swellX * 40.0), (rippleY * 0.9 + swellY * 40.0), 1.0));

    float3 r = reflect(float3(0.0, 0.0, -1.0), n);
    half3 c = studio(r);
    // Metal is brighter at grazing angles.
    half fresnel = half(0.65 + 0.35 * (1.0 - n.z));
    c *= fresnel * half3(0.96h, 0.98h, 1.04h);
    return half4(dither(c, p), 1);
}
