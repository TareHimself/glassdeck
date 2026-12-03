// The glassdeck Slang API, version 1.

[__AttributeUsage(_AttributeTargets.Function)]
public struct CanvasAttribute {};

[__AttributeUsage(_AttributeTargets.Function)]
public struct EffectAttribute {};

[__AttributeUsage(_AttributeTargets.Function)]
public struct PassAttribute { int order; };

[__AttributeUsage(_AttributeTargets.Var)]
public struct TargetAttribute {};

[__AttributeUsage(_AttributeTargets.Struct)]
public struct InputsAttribute {};

[__AttributeUsage(_AttributeTargets.Function)]
[__AttributeUsage(_AttributeTargets.Var)]
public struct ScaleAttribute { float scale; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct FrameRateAttribute { int fps; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct WritesAttribute { string target; };

// Image formats. A [Target] needs exactly one.

// 8 bits a channel, 0 to 1
[__AttributeUsage(_AttributeTargets.Var)]
public struct FormatRGBA8Attribute {};

// 16-bit floats, for slow fades and values past 1
[__AttributeUsage(_AttributeTargets.Var)]
public struct FormatRGBA16FAttribute {};

[__AttributeUsage(_AttributeTargets.Var)]
public struct FeedbackAttribute {};

public struct Frame {
    public float time;
    public float delta;
    public uint index;
    public float2 resolution;
    public float2 panel;
};

public struct Pixel {
    public float2 uv;
    public float2 position;
};

// A key on the board, in panel pixels (1920 x 1080), whatever the effect layer's scale
public struct Key {
    public uint index;
    public float2 center;
    public float2 size;
};

// A key press an [Effect] draws
public struct Press {
    public Key key;
    // Seconds since the key went down
    public float age;
    // Seconds since it came up; negative while it's held
    public float released;
};

public uniform Frame frame;

// Smooth bump: 1 at `centre`, 0 from `radius` out. Close to a gaussian, without exp.
public half bump(float2 p, float2 centre, float radius) {
    float2 d = p - centre;
    half x = half(saturate(1.0 - dot(d, d) / (radius * radius)));
    return x * x * (3.0h - 2.0h * x);
}

// Copyright 2020 Mark Jarzynski & Marc Olano, MIT: see LICENSE.pcg3d (github.com/markjarzynski/PCG3D).
// All whole numbers, so every GPU agrees.
uint3 pcg3d(uint3 v) {
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

// Three random values for a cell, from 0 up to but not including 1. Another seed gives others. Cheaper
// than calling random three times.
public float3 random3(int2 cell, uint seed = 0) {
    // 24 bits, which a float holds exactly
    return float3(pcg3d(uint3(uint2(cell), seed)) >> 8u) * (1.0 / 16777216.0);
}

// The first of random3's values.
public float random(int2 cell, uint seed = 0) {
    return random3(cell, seed).x;
}

// Interleaved gradient noise added at 8-bit scale, which breaks up banding in slow gradients.
public half3 dither(half3 c, Pixel p) {
    float2 at = p.uv * frame.resolution;
    float noise = frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))));
    return c + half((noise - 0.5) / 255.0);
}
