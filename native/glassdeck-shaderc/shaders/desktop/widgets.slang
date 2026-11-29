// ../widgets.slang for desktop GL, where glassdeck-gpu's tests run it. GL has no pointers or texture
// table, so `scene` holds shapes and then their data, and textures come from a short array.

#include "../shared/widget_shading.slang"

static const uint IMAGES = 8;
static const uint SHAPE_BYTES = 160;

// Shape, with `data` as a byte offset in `scene`
struct SceneShape
{
    float4 local;
    float4 axes;
    float2 origin;
    uint kind;
    uint paint_kind;
    float4 a;
    float4 b;
    float4 first;
    float4 second;
    float4 paint;
    float4 colour_at;
    uint2 data;
    uint image;
    uint padding;
};

struct Pass
{
    float2 area;
    uint turned;
    uint first_shape;
};

[[vk::binding(0, 0)]] ConstantBuffer<Pass> pass;
[[vk::binding(1, 0)]] ByteAddressBuffer scene;
[[vk::binding(2, 0)]] Sampler2D images[IMAGES];

struct BufferedShape : IShape
{
    typedef uint Data;

    SceneShape shape;

    property ShapeKind kind { get { return (ShapeKind)shape.kind; } }
    property PaintKind paint_kind { get { return (PaintKind)shape.paint_kind; } }
    property float4 a { get { return shape.a; } }
    property float4 b { get { return shape.b; } }
    property float4 first { get { return shape.first; } }
    property float4 second { get { return shape.second; } }
    property float4 paint { get { return shape.paint; } }
    property float4 colour_at { get { return shape.colour_at; } }

    property Data data { get { return shape.data.x; } }

    static float4 texel(Data data, int i)
    {
        return asfloat(scene.Load4(data + 16 * uint(i)));
    }

    float4 sampleImage(float2 uv)
    {
        [ForceUnroll]
        for (uint i = 0; i < IMAGES; i++)
        {
            if (i == shape.image)
                return images[i].SampleLevel(uv, 0.0);
        }
        return 0.0;
    }
}

struct Varyings
{
    float4 position : SV_Position;
    float2 p;
    nointerpolation uint shape;
};

[shader("vertex")]
Varyings vertexMain(uint id: SV_VulkanVertexID)
{
    uint index = pass.first_shape + id / 6;
    SceneShape shape = scene.Load<SceneShape>(index * SHAPE_BYTES);

    Varyings out;
    out.p = localCorner(shape.local, id % 6);
    out.position = clipPosition(out.p, shape.origin, shape.axes, pass.area, pass.turned);
    out.shape = index;
    return out;
}

[shader("fragment")]
float4 fragmentMain(Varyings in) : SV_Target
{
    return shade(BufferedShape(scene.Load<SceneShape>(in.shape * SHAPE_BYTES)), in.p);
}
