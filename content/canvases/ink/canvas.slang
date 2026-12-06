import glassdeck;

// The newest key presses first, from keyboard.luau.
[Inputs]
struct Inputs {
    // Where each pressed key's middle is, in panel pixels.
    float pressX[8];
    float pressY[8];
    // Seconds since each key went down.
    float pressAge[8];
    // 1 while the key is held, 0 once it's up.
    float pressHeld[8];
}

// The fluid as it was last frame: velocity in xy, in flow cells a second with y pointing down, pressure
// in z and swirl in w.
[Target] [Feedback] [Scale(0.25)] [FormatRGBA16F]
Sampler2D<half4> flow;

// The dye the keys push out, carried along by the fluid.
[Target] [Feedback] [Scale(0.5)] [FormatRGBA16F]
Sampler2D<half4> dye;

static const int SLOTS = 8;
static const float FLOW_SCALE = 0.25;
static const float DYE_SCALE = 0.5;

// A press throws dye up from under its key for this long.
static const float BURST_SECONDS = 0.1;
static const float BURST_SPIN = 180.0;
static const float BURST_REACH = 100.0;
static const float BURST_DYE_REACH = 55.0;
// A key held longer than this keeps lifting dye.
static const float HELD_AFTER = 0.15;
static const float HELD_SPIN = 1500.0;
static const float HELD_REACH = 70.0;
static const float HELD_DYE_REACH = 37.0;
// Where the hues start, so the left of the board opens yellow, and how far they turn across the panel.
static const float FIRST_HUE = 0.12;
static const float HUE_ACROSS = 0.65;
// Keeps small eddies turning where there's dye, so it curls instead of smearing.
static const float SWIRL = 26.0;
// How much of last frame's pressure each step starts from.
static const float PRESSURE_KEPT = 0.8;
static const float DRAG = 0.3;
static const float FADE = 0.4;
// The longest step a slow frame takes, so the fluid can't blow up.
static const float LONGEST_STEP = 0.05;

// Fully saturated colour round the hue circle, softened a little towards white.
float3 tint(float hue) {
    float3 pure = saturate(abs(frac(hue + float3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0);
    return lerp(float3(1.0), pure, 0.85);
}

float2 pressedAt(Inputs i, int k) {
    return float2(i.pressX[k], i.pressY[k]);
}

// Fluid turning round a point, fastest partway out. Turning fluid can't bunch up, so it needs no pressure
// to stay smooth.
float2 eddy(float2 off, float reach) {
    return float2(-off.y, off.x) / reach * float(bump(off, float2(0.0), reach));
}

// Two eddies either side of `at`, turning opposite ways, so the fluid between them rises. `lean` makes
// one side stronger, which tips the plume over.
float2 rising(float2 position, float2 at, float reach, float lean) {
    float2 apart = float2(reach * 0.5, 0.0);
    return eddy(position - at + apart, reach) * -(1.0 + lean) + eddy(position - at - apart, reach) * (1.0 - lean);
}

[Pass(0)] [Writes("flow")]
half4 stir(Pixel p, Inputs i) {
    float2 texel = 1.0 / frame.resolution;
    float dt = min(frame.delta, LONGEST_STEP);
    float4 c = float4(flow.Sample(p.uv));
    float4 left = float4(flow.Sample(p.uv - float2(texel.x, 0.0)));
    float4 right = float4(flow.Sample(p.uv + float2(texel.x, 0.0)));
    float4 above = float4(flow.Sample(p.uv - float2(0.0, texel.y)));
    float4 below = float4(flow.Sample(p.uv + float2(0.0, texel.y)));

    // One more step each frame towards a fluid that neither bunches up nor thins out.
    float spreading = 0.5 * (right.x - left.x + below.y - above.y);
    float pressure = (PRESSURE_KEPT * (left.z + right.z + above.z + below.z) - spreading) * 0.25;

    // Carried along by itself, pushed down the pressure slope, and nudged round its own eddies.
    float2 v = float2(flow.Sample(p.uv - c.xy * dt * texel).xy);
    v -= PRESSURE_KEPT * float2(right.z - left.z, below.z - above.z);
    float swirl = 0.5 * (left.y - right.y + below.x - above.x);
    float2 turning = 0.5 * float2(abs(above.w) - abs(below.w), abs(right.w) - abs(left.w));
    // Only where there's dye: everywhere, this push feeds eddies faster than drag slows them, and the fluid
    // never stops speeding up.
    float3 dyed = float3(dye.Sample(p.uv).rgb);
    float inked = saturate(max(dyed.r, max(dyed.g, dyed.b)));
    v += turning / (length(turning) + 1e-4) * SWIRL * c.w * dt * inked;

    for (int k = 0; k < SLOTS; k++) {
        float2 at = pressedAt(i, k);
        float age = i.pressAge[k];
        float lean = (random(int2(at)) - 0.5) * 0.6;
        if (age < BURST_SECONDS) {
            v += rising(p.position, at, BURST_REACH, lean) * BURST_SPIN * (dt / BURST_SECONDS);
        }
        if (i.pressHeld[k] > 0.5 && age > HELD_AFTER) {
            v += rising(p.position, at, HELD_REACH, lean) * HELD_SPIN * dt;
        }
    }
    v /= 1.0 + DRAG * dt;
    return half4(half2(v), half(pressure), half(swirl));
}

[Pass(1)] [Writes("dye")]
half4 carry(Pixel p, Inputs i) {
    float dt = min(frame.delta, LONGEST_STEP);
    float2 flowTexel = 1.0 / (frame.panel * FLOW_SCALE);
    float2 v = float2(flow.Sample(p.uv).xy);
    float3 c = float3(dye.Sample(p.uv - v * dt * flowTexel).rgb) / (1.0 + FADE * dt);

    for (int k = 0; k < SLOTS; k++) {
        float2 at = pressedAt(i, k);
        float age = i.pressAge[k];
        // Each key has its own colour, which drifts round the hue circle over time.
        float3 colour = tint(FIRST_HUE + at.x / frame.panel.x * HUE_ACROSS + frame.time * 0.02);
        if (age < BURST_SECONDS) {
            c += colour * 1.5 * float(bump(p.position, at, BURST_DYE_REACH)) * (dt / BURST_SECONDS);
        }
        if (i.pressHeld[k] > 0.5 && age > HELD_AFTER) {
            c += colour * 5.0 * dt * float(bump(p.position, at, HELD_DYE_REACH));
        }
    }
    return half4(half3(c), 1.0h);
}

[Canvas] [Scale(0.5)]
half4 show(Pixel p, Inputs i) {
    float2 texel = 1.0 / (frame.panel * DYE_SCALE);
    float3 c = float3(dye.Sample(p.uv).rgb);
    float3 left = float3(dye.Sample(p.uv - float2(texel.x, 0.0)).rgb);
    float3 right = float3(dye.Sample(p.uv + float2(texel.x, 0.0)).rgb);
    float3 above = float3(dye.Sample(p.uv - float2(0.0, texel.y)).rgb);
    float3 below = float3(dye.Sample(p.uv + float2(0.0, texel.y)).rgb);

    // Thick dye stands up like a wet surface, lit from the top left.
    float3 n = normalize(float3(length(right) - length(left), length(above) - length(below), 0.05));
    float3 light = normalize(float3(-0.3, 0.5, 0.8));
    float lit = saturate(dot(n, light));

    // A soft glow from the dye around this pixel.
    float2 far = texel * 14.0;
    float3 glow = float3(dye.Sample(p.uv + far).rgb) + float3(dye.Sample(p.uv - far).rgb)
        + float3(dye.Sample(p.uv + float2(far.x, -far.y)).rgb) + float3(dye.Sample(p.uv + float2(-far.x, far.y)).rgb);

    float3 col = c * (0.5 + 0.8 * lit) + glow * 0.1;
    col = 1.0 - exp(-col * 1.5);
    float shine = pow(saturate(dot(reflect(-light, n), float3(0.0, 0.0, 1.0))), 28.0);
    col += shine * smoothstep(0.02, 0.3, length(c)) * 0.3;

    float3 deep = lerp(float3(0.028, 0.020, 0.055), float3(0.010, 0.012, 0.022), p.uv.y);
    col += deep * (1.0 - saturate(max(col.r, max(col.g, col.b))));
    return half4(dither(half3(col), p), 1.0h);
}
