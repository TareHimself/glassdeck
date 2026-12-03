import glassdeck;

[Inputs]
struct Inputs {
    float distance;
    float speed;
}

static const int LAYERS = 3;
static const float TAU = 6.2831853;

// Stars streaking out from the middle: cells around the circle and along the log of the distance
// from it, so they speed up as they near the edge, as they would flying past.
half streaks(float angle, float depth, int layer, Inputs i) {
    float n = float(layer);
    float spokes = 90.0 + 70.0 * n;
    float a = angle * spokes;
    float along = depth * (2.0 + n) - i.distance * (1.4 + 0.5 * n);
    // Whether it's lit, where it is across its cell, and how bright
    float3 r = random3(int2(floor(float2(a, along))), uint(layer));
    float lit = step(0.72, r.x);
    float across = abs(frac(a) - (0.25 + 0.5 * r.y));
    float thin = saturate(1.0 - across * 6.0);
    float length = 0.25 + 0.6 * i.speed;
    float head = frac(along);
    float tail = smoothstep(0.0, length, head) * step(head, length);
    return half(lit * thin * thin * tail * (0.4 + 0.6 * r.z));
}

[Canvas]
half4 warp(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 d = (p.uv - 0.5) * float2(aspect, 1.0);
    float r = length(d);
    float angle = atan2(d.y, d.x) / TAU + 0.5;
    float depth = log(max(r, 1e-3));

    half3 c = lerp(half3(0.1h, 0.165h, 0.42h), half3(0.02h, 0.02h, 0.06h), half(saturate(r * 1.6)));
    c += half3(1.0h, 1.0h, 1.0h) * bump(d, float2(0.0, 0.0), 0.09) + half3(0.55h, 0.65h, 1.0h) * bump(d, float2(0.0, 0.0), 0.3) * 0.35h;

    half3 star = half3(0.0h);
    for (int k = 0; k < LAYERS; k++) {
        star += streaks(angle, depth, k, i);
    }
    // Faint near the middle, where they're far away.
    star *= half(saturate(r * 3.0));
    c += half3(0.63h, 0.78h, 1.0h) * star;
    return half4(dither(c, p), 1);
}
