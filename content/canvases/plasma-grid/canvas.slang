import glassdeck;

[Inputs]
struct Inputs {
    float bass; float mid; float treble;
    float beat;
    float phase;
}

// Grid squares down the screen: 36 px apart on the 1080 px panel.
static const float ROWS = 30.0;
static const float LINE_WIDTH = 0.05;
static const float TAU = 6.2831853;

// A smooth field from overlapping waves, from -1 to 1.
float plasma(float2 q, float t) {
    float v = sin(q.x * 3.1 + t);
    v += sin(q.y * 4.3 - t * 0.7);
    v += sin((q.x + q.y) * 2.4 + t * 1.3);
    v += sin(length(q - float2(0.9, 0.5)) * 6.0 - t * 1.9);
    return v * 0.25;
}

// How much of a grid line covers this pixel, across `along` grid units, smoothed over one pixel.
float line(float along) {
    float d = abs(frac(along + 0.5) - 0.5);
    float pixel = fwidth(along);
    return 1.0 - smoothstep(LINE_WIDTH * 0.5, LINE_WIDTH * 0.5 + pixel, d);
}

half3 palette(float t) {
    return half3(0.5 + 0.5 * cos(TAU * (t + float3(0.0, 0.33, 0.67))));
}

[Canvas]
half4 grid(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 q = float2(p.uv.x * aspect, p.uv.y);
    float y = p.uv.y;

    half3 c = y < 0.6
        ? lerp(half3(0.027h, 0.008h, 0.1h), half3(0.165h, 0.043h, 0.29h), half(y / 0.6))
        : lerp(half3(0.165h, 0.043h, 0.29h), half3(1.0h, 0.24h, 0.6h), half((y - 0.6) / 0.4));

    // The plasma bends the grid, harder with the bass.
    float field = plasma(q, i.phase);
    float bend = 0.18 + 0.5 * i.bass;
    float2 g = q * ROWS + float2(plasma(q + 3.7, i.phase * 0.8), field) * bend * 2.0;

    half3 pink = half3(1.0h, 0.31h, 0.78h);
    half3 cyan = half3(0.31h, 0.78h, 1.0h);
    half glow = half(0.45 + 0.55 * i.mid + 0.8 * i.beat);
    c += pink * half(line(g.y)) * glow;
    c += cyan * half(line(g.x)) * glow;

    // The plasma itself, a soft wash of colour that the treble brings up.
    c += palette(field * 0.5 + i.phase * 0.05) * half(0.06 + 0.18 * i.treble) * half(0.5 + 0.5 * field);
    c = c / (half3(1.0h) + c * 0.35h);
    return half4(dither(c, p), 1);
}
