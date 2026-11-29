#include "shared/widget_shading.slang"

[[vk::push_constant]] ConstantBuffer<WidgetRoot> root;
[[vk::binding(0, 0)]] Texture2D<float4> images[];
[[vk::binding(1, 0)]] SamplerState samplers[];

// Every address is a multiple of 16, so Mesa can load a float4 at once.
struct ShapePointer : IShape
{
    typedef float4* Data;

    Shape* shape;

    property ShapeKind kind { get { return shape->kind; } }
    property PaintKind paint_kind { get { return shape->paint_kind; } }
    property float4 a { get { return loadAligned<16>(&shape->a); } }
    property float4 b { get { return loadAligned<16>(&shape->b); } }
    property float4 first { get { return loadAligned<16>(&shape->first); } }
    property float4 second { get { return loadAligned<16>(&shape->second); } }
    property float4 paint { get { return loadAligned<16>(&shape->paint); } }
    property float4 colour_at { get { return loadAligned<16>(&shape->colour_at); } }

    property Data data { get { return shape->data; } }

    static float4 texel(Data data, int i)
    {
        return loadAligned<16>(data + i);
    }

    float4 sampleImage(float2 uv)
    {
        return images[NonUniformResourceIndex(shape->image)].SampleLevel(samplers[0], uv, 0.0);
    }
}

struct Varyings
{
    float4 position : SV_Position;
    float2 p;
    nointerpolation uint shape;
};

[shader("vertex")]
Varyings vertexMain(uint id: SV_VertexID)
{
    uint index = id / 6;
    Shape* shape = root.shapes + index;

    Varyings out;
    out.p = localCorner(loadAligned<16>(&shape->local), id % 6);
    out.position = clipPosition(out.p, loadAligned<16>(&shape->origin), loadAligned<16>(&shape->axes), root.area, root.turned);
    out.shape = index;
    return out;
}

[shader("fragment")]
float4 fragmentMain(Varyings in) : SV_Target
{
    return shade(ShapePointer(root.shapes + in.shape), in.p);
}
