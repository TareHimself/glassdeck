import glassdeck;

[Inputs]
struct Inputs {
    float distance;
    float speed;
}

static const int LAYERS = 3;
static const float TAU = 6.2831853;

// Dave Hoskins' hash: no sin, which is slow on this GPU.
float hash(float2 q) {
    float3 p3 = frac(float3(q.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

// Stars streaking out from the middle: cells around the circle and along the log of the distance
// from it, so they speed up as they near the edge, as they would flying past.
half streaks(float angle, float depth, float n, Inputs i) {
    float spokes = 90.0 + 70.0 * n;
    float a = angle * spokes;
    float along = depth * (2.0 + n) - i.distance * (1.4 + 0.5 * n);
    float2 cell = float2(floor(a), floor(along));
    float seed = hash(cell + n * 17.0);
    float lit = step(0.72, seed);
    float across = abs(frac(a) - (0.25 + 0.5 * hash(cell + 3.0)) );
    float thin = saturate(1.0 - across * 6.0);
    float length = 0.25 + 0.6 * i.speed;
    float head = frac(along);
    float tail = smoothstep(0.0, length, head) * step(head, length);
    return half(lit * thin * thin * tail * (0.4 + 0.6 * hash(cell + 9.0)));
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
        star += streaks(angle, depth, float(k), i);
    }
    // Faint near the middle, where they're far away.
    star *= half(saturate(r * 3.0));
    c += half3(0.63h, 0.78h, 1.0h) * star;
    return half4(dither(c, p), 1);
}
