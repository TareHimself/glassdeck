struct Quad
{
    float4 bounds;
    float4 uv;
    uint image;
    uint sampler;
};

struct Root
{
    Quad* quads;
    float2 pixelToClip;
    float opacity;
    uint mask;
};

[[vk::push_constant]] ConstantBuffer<Root> root;
[[vk::binding(0, 0)]] Texture2D<float4> images[];
[[vk::binding(1, 0)]] SamplerState samplers[];

struct Varyings
{
    float4 position : SV_Position;
    float2 uv;
    nointerpolation uint image;
    nointerpolation uint sampler;
};

[shader("vertex")]
Varyings vertexMain(uint id: SV_VertexID)
{
    Quad quad = root.quads[id / 6];
    uint corner = id % 6;
    float2 t = float2(
        corner == 1 || corner == 2 || corner == 4 ? 1.0 : 0.0,
        corner == 2 || corner == 4 || corner == 5 ? 1.0 : 0.0);

    Varyings out;
    out.position = float4(lerp(quad.bounds.xy, quad.bounds.zw, t) * root.pixelToClip - 1.0, 0.0, 1.0);
    out.uv = lerp(quad.uv.xy, quad.uv.zw, t);
    out.image = quad.image;
    out.sampler = quad.sampler;
    return out;
}

[shader("fragment")]
float4 fragmentMain(Varyings in) : SV_Target
{
    float4 color = images[NonUniformResourceIndex(in.image)].Sample(
        samplers[NonUniformResourceIndex(in.sampler)], in.uv);
    float mask = images[root.mask].SampleLevel(samplers[0], in.uv, 0.0).r;
    return color * mask * root.opacity;
}
