#version 430 core
layout(row_major) uniform;
layout(row_major) buffer;
struct Pass_std140_0
{
    vec2 area_0;
    uint turned_0;
    uint first_shape_0;
};

layout(binding = 0)
layout(std140) uniform block_Pass_std140_0
{
    vec2 area_0;
    uint turned_0;
    uint first_shape_0;
}pass_0;
layout(std430, binding = 1) readonly buffer StructuredBuffer_float_t_0 {
    float _data[];
} scene_0;
vec2 localCorner_0(vec4 local_0, uint corner_0)
{
    bool _S1;
    if(corner_0 == 1U)
    {
        _S1 = true;
    }
    else
    {
        _S1 = corner_0 == 4U;
    }
    if(_S1)
    {
        _S1 = true;
    }
    else
    {
        _S1 = corner_0 == 5U;
    }
    float _S2;
    if(_S1)
    {
        _S2 = 1.0;
    }
    else
    {
        _S2 = 0.0;
    }
    if(corner_0 == 2U)
    {
        _S1 = true;
    }
    else
    {
        _S1 = corner_0 == 3U;
    }
    if(_S1)
    {
        _S1 = true;
    }
    else
    {
        _S1 = corner_0 == 5U;
    }
    float _S3;
    if(_S1)
    {
        _S3 = 1.0;
    }
    else
    {
        _S3 = 0.0;
    }
    return local_0.xy + local_0.zw * vec2(_S2, _S3);
}

vec4 clipPosition_0(vec2 p_0, vec2 origin_0, vec4 axes_0, vec2 area_1, uint turned_1)
{
    vec2 position_0 = origin_0 + axes_0.xy * p_0.x + axes_0.zw * p_0.y;
    vec2 screen_0;
    if(turned_1 != 0U)
    {
        screen_0 = area_1 - position_0;
    }
    else
    {
        screen_0 = position_0;
    }
    return vec4(screen_0 / area_1 * 2.0 - 1.0, 0.0, 1.0);
}

layout(location = 0)
out vec2 entryPointParam_vertexMain_p_0;

flat layout(location = 1)
out uint entryPointParam_vertexMain_shape_0;

struct Varyings_0
{
    vec4 position_1;
    vec2 p_1;
    uint shape_0;
};

void main()
{
    uint _S4 = uint(gl_VertexID);
    uint index_0 = pass_0.first_shape_0 + _S4 / 6U;
    uint _S5 = index_0 * 160U;
    vec4 _S6 = vec4(scene_0._data[uint((_S5 + 16U) / 4U)], scene_0._data[uint((_S5 + 20U) / 4U)], scene_0._data[uint((_S5 + 24U) / 4U)], scene_0._data[uint((_S5 + 28U) / 4U)]);
    vec2 _S7 = vec2(scene_0._data[uint((_S5 + 32U) / 4U)], scene_0._data[uint((_S5 + 36U) / 4U)]);
    Varyings_0 out_0;
    vec2 _S8 = localCorner_0(vec4(scene_0._data[uint(_S5 / 4U)], scene_0._data[uint((_S5 + 4U) / 4U)], scene_0._data[uint((_S5 + 8U) / 4U)], scene_0._data[uint((_S5 + 12U) / 4U)]), _S4 % 6U);
    out_0.p_1 = _S8;
    out_0.position_1 = clipPosition_0(_S8, _S7, _S6, pass_0.area_0, pass_0.turned_0);
    out_0.shape_0 = index_0;
    Varyings_0 _S9 = out_0;
    gl_Position = out_0.position_1;
    entryPointParam_vertexMain_p_0 = _S9.p_1;
    entryPointParam_vertexMain_shape_0 = _S9.shape_0;
    return;
}

