// Only compiled to SPIR-V, for layout.py: it uses every struct that Rust writes and shaders read.

#include "widget_shape.slang"

[[vk::push_constant]] ConstantBuffer<WidgetRoot> root;

[shader("vertex")]
float4 vertexMain(uint id: SV_VertexID) : SV_Position
{
    Shape shape = root.shapes[id / 6];
    return float4(shape.origin + shape.data[0].xy, 0.0, 1.0);
}
