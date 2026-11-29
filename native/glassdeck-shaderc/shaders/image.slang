struct Root
{
    // The buffer's, in pixels
    float2 size;
    // 1 to draw the picture a half turn round
    uint turned;
    uint unused;
};

[[vk::push_constant]] ConstantBuffer<Root> root;
[[vk::binding(0, 0)]] Sampler2D<float4> picture;

[shader("vertex")]
float4 vertexMain(uint id: SV_VertexID) : SV_Position
{
    return float4(id == 1 ? 3.0 : -1.0, id == 2 ? 3.0 : -1.0, 0.0, 1.0);
}

[shader("fragment")]
float4 fragmentMain(float4 at: SV_Position) : SV_Target
{
    float2 place = root.turned == 0 ? at.xy : root.size - at.xy;
    return float4(picture.Sample(place / root.size).rgb, 1.0);
}
