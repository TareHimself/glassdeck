import glassdeck;

static const float SPREAD_SECONDS = 0.5;
static const float SECOND_RING_AFTER = 0.12;
static const half3 TEAL = half3(0.44h, 0.83h, 0.88h);

[Effect]
half4 ripple(Press press, float2 local) {
    float reach = max(press.key.size.x, press.key.size.y) * 2.0;
    half4 colour = half4(0.0h);
    for (int n = 0; n < 2; n++) {
        float t = press.age - float(n) * SECOND_RING_AFTER;
        if (t < 0.0) continue;
        float spread = saturate(t / SPREAD_SECONDS);
        half edge = half(1.0 - smoothstep(0.0, 4.0, abs(length(local) - spread * reach)));
        half fade = half((1.0 - spread) * (1.0 - spread)) * (n == 0 ? 1.0h : 0.6h);
        colour += half4(TEAL * edge * fade, edge * fade);
    }
    return colour;
}
