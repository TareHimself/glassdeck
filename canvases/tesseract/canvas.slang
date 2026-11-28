import glassdeck;

[Inputs]
struct Inputs {
    float xs[16];
    float ys[16];
    float zs[16];
    float2 lowest;
    float2 highest;
    half3 first;
    half3 second;
}

// The cube's faces and edges, soft enough to draw at half size.
[Target] [Scale(0.5)] [Format("rgba16f")]
Sampler2D<half4> shape;

static const int CORNERS = 16;
static const int AXES = 4;
static const float EDGE_WIDTH = 0.0045;
// How far past the cube's bounds an edge's glow still shows
static const float GLOW_REACH = 0.15;

float2 corner(Inputs i, int k) {
    return float2(i.xs[k], i.ys[k]);
}

float cross2(float2 a, float2 b) {
    return a.x * b.y - a.y * b.x;
}

// Inside a flat quad, wound either way: on the same side of all four edges.
bool inside(float2 q, float2 a, float2 b, float2 c, float2 d) {
    float s0 = cross2(b - a, q - a), s1 = cross2(c - b, q - b), s2 = cross2(d - c, q - c), s3 = cross2(a - d, q - d);
    return (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
}

float segment(float2 q, float2 a, float2 b) {
    float2 ab = b - a;
    float t = saturate(dot(q - a, ab) / max(dot(ab, ab), 1e-6));
    return length(q - a - ab * t);
}

[Pass(0)] [Writes("shape")]
half4 draw(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 q = float2((p.uv.x * 2.0 - 1.0) * aspect, 1.0 - p.uv.y * 2.0);
    // Most of the screen is empty: only pixels near the cube look at its faces and edges.
    if (any(q < i.lowest - GLOW_REACH) || any(q > i.highest + GLOW_REACH)) return half4(0.0h, 0.0h, 0.0h, 1.0h);

    // Faces: each pair of axes spans 4 squares, one for each setting of the other two. Glass, so
    // they add up where they overlap; nearer ones a little brighter.
    half3 c = half3(0.0h);
    int plane = 0;
    for (int a = 0; a < AXES; a++) {
        for (int b = a + 1; b < AXES; b++) {
            int along = 1 << a;
            int across = 1 << b;
            half3 tint = lerp(i.first, i.second, half(float(plane) / 5.0));
            for (int k = 0; k < CORNERS; k++) {
                if ((k & (along | across)) != 0) continue;
                float2 c0 = corner(i, k), c1 = corner(i, k | along), c2 = corner(i, k | along | across), c3 = corner(i, k | across);
                if (inside(q, c0, c1, c2, c3)) {
                    float depth = (i.zs[k] + i.zs[k | along | across]) * 0.5;
                    c += tint * half(clamp(0.11 + 0.035 * depth, 0.04, 0.2));
                }
            }
            plane++;
        }
    }

    // Edges: corners one bit apart, glowing without exp.
    float glow = 0.0;
    for (int k = 0; k < CORNERS; k++) {
        for (int a = 0; a < AXES; a++) {
            int bit = 1 << a;
            if ((k & bit) != 0) continue;
            float d = segment(q, corner(i, k), corner(i, k | bit));
            glow += EDGE_WIDTH * EDGE_WIDTH / (EDGE_WIDTH * EDGE_WIDTH + d * d);
        }
    }
    c += lerp(half3(0.85h, 0.95h, 1.0h), i.first, 0.35h) * half(glow * 0.55);
    return half4(c, 1.0h);
}

[Canvas]
half4 show(Pixel p, Inputs i) {
    float2 d = p.uv - 0.5;
    half vignette = half(1.0 - 0.9 * dot(d, d));
    half3 ground = lerp(half3(0.02h, 0.05h, 0.08h), half3(0.03h, 0.03h, 0.09h), half(p.uv.y)) * vignette;
    half3 c = ground + shape.Sample(p.uv).rgb;
    c = c / (half3(1.0h) + c * 0.5h);
    return half4(dither(c, p), 1);
}
