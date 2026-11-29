struct Vertex
{
    float2 position;
    float4 color;
};

struct Root
{
    Vertex* vertices;
    float4 tint;
};

[[vk::push_constant]] ConstantBuffer<Root> root;

struct Varyings
{
    float4 position : SV_Position;
    float4 color;
};

[shader("vertex")]
Varyings vertexMain(uint id: SV_VertexID)
{
    Vertex vertex = root.vertices[id];
    return { float4(vertex.position, 0.0, 1.0), vertex.color };
}

[shader("fragment")]
float4 fragmentMain(Varyings in) : SV_Target
{
    return in.color * root.tint;
}
