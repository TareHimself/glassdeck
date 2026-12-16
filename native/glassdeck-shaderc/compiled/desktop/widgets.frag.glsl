#version 430 core
layout(row_major) uniform;
layout(row_major) buffer;
layout(std430, binding = 1) readonly buffer StructuredBuffer_float_t_0 {
    float _data[];
} scene_0;
layout(std430, binding = 1) readonly buffer StructuredBuffer_uint_t_0 {
    uint _data[];
} scene_1;
layout(binding = 2)
uniform sampler2D  images_0[8];

struct SceneShape_0
{
    vec4 local_0;
    vec4 axes_0;
    vec2 origin_0;
    uint kind_0;
    uint paint_kind_0;
    vec4 a_0;
    vec4 b_0;
    vec4 first_0;
    vec4 second_0;
    vec4 paint_0;
    vec4 colour_at_0;
    uvec2 data_0;
    uint image_0;
    uint padding_0;
};

struct BufferedShape_0
{
    SceneShape_0 shape_0;
};

BufferedShape_0 BufferedShape_x24init_0(SceneShape_0 shape_1)
{
    BufferedShape_0 _S1;
    _S1.shape_0 = shape_1;
    return _S1;
}

vec4 BufferedShape_a_get_0(BufferedShape_0 this_0)
{
    return this_0.shape_0.a_0;
}

vec4 BufferedShape_colour_at_get_0(BufferedShape_0 this_1)
{
    return this_1.shape_0.colour_at_0;
}

vec4 BufferedShape_sampleImage_0(BufferedShape_0 this_2, vec2 uv_0)
{
    if(0U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[0U]), (uv_0), (0.0)));
    }
    if(1U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[1U]), (uv_0), (0.0)));
    }
    if(2U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[2U]), (uv_0), (0.0)));
    }
    if(3U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[3U]), (uv_0), (0.0)));
    }
    if(4U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[4U]), (uv_0), (0.0)));
    }
    if(5U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[5U]), (uv_0), (0.0)));
    }
    if(6U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[6U]), (uv_0), (0.0)));
    }
    if(7U == (this_2.shape_0.image_0))
    {
        return (textureLod((images_0[7U]), (uv_0), (0.0)));
    }
    return vec4(0.0);
}

vec4 BufferedShape_b_get_0(BufferedShape_0 this_3)
{
    return this_3.shape_0.b_0;
}

vec4 shadeLayer_0(BufferedShape_0 shape_2, vec2 p_0)
{
    vec4 a_1 = BufferedShape_a_get_0(shape_2);
    vec4 at_0 = BufferedShape_colour_at_get_0(shape_2);
    return BufferedShape_sampleImage_0(shape_2, mix(at_0.xy, at_0.zw, (p_0 - a_1.xy) / a_1.zw)) * BufferedShape_b_get_0(shape_2).x;
}

float roundBox_0(vec2 at_1, vec2 halfSize_0, float radius_0)
{
    vec2 q_0 = abs(at_1) - halfSize_0 + radius_0;
    return length(max(q_0, vec2(0.0))) + min(max(q_0.x, q_0.y), 0.0) - radius_0;
}

float coverage_0(float distance_0)
{
    return clamp(0.5 - distance_0, 0.0, 1.0);
}

vec4 BufferedShape_first_get_0(BufferedShape_0 this_4)
{
    return this_4.shape_0.first_0;
}

vec4 shadeShadow_0(BufferedShape_0 shape_3, vec2 p_1)
{
    vec4 a_2 = BufferedShape_a_get_0(shape_3);
    vec2 b_1 = BufferedShape_b_get_0(shape_3).xy;
    float d_0 = roundBox_0(p_1 - a_2.xy, a_2.zw, b_1.x);
    float _S2 = b_1.y;
    float t_0 = clamp(0.5 - d_0 / max(_S2, 9.99999997475242708e-07), 0.0, 1.0);
    vec4 _S3 = BufferedShape_first_get_0(shape_3);
    float _S4;
    if(_S2 > 0.0)
    {
        _S4 = t_0 * t_0 * (3.0 - 2.0 * t_0);
    }
    else
    {
        _S4 = coverage_0(d_0);
    }
    return _S3 * _S4;
}

uint BufferedShape_paint_kind_get_0(BufferedShape_0 this_5)
{
    return this_5.shape_0.paint_kind_0;
}

vec4 BufferedShape_paint_get_0(BufferedShape_0 this_6)
{
    return this_6.shape_0.paint_0;
}

vec4 fillAt_0(BufferedShape_0 shape_4, vec2 p_2)
{
    uint kind_1 = BufferedShape_paint_kind_get_0(shape_4);
    if(kind_1 == 0U)
    {
        return BufferedShape_first_get_0(shape_4);
    }
    vec4 paint_1 = BufferedShape_paint_get_0(shape_4);
    float t_1;
    if(kind_1 == 1U)
    {
        vec2 _S5 = paint_1.xy;
        vec2 along_0 = paint_1.zw - _S5;
        t_1 = dot(p_2 - _S5, along_0) / max(dot(along_0, along_0), 9.99999997475242708e-07);
    }
    else
    {
        t_1 = length(p_2 - paint_1.xy) / max(paint_1.z, 9.99999997475242708e-07);
    }
    vec4 ends_0 = BufferedShape_colour_at_get_0(shape_4);
    return BufferedShape_sampleImage_0(shape_4, mix(ends_0.xy, ends_0.zw, vec2(clamp(t_1, 0.0, 1.0))));
}

uint crossing_0(float c0_0, float c1_0, float c2_0)
{
    uint _S6;
    if(c0_0 > 0.0)
    {
        _S6 = 2U;
    }
    else
    {
        _S6 = 0U;
    }
    uint _S7;
    if(c1_0 > 0.0)
    {
        _S7 = 4U;
    }
    else
    {
        _S7 = 0U;
    }
    uint _S8 = _S6 + _S7;
    if(c2_0 > 0.0)
    {
        _S6 = 8U;
    }
    else
    {
        _S6 = 0U;
    }
    return (11892U >> (_S8 + _S6)) & 3U;
}

vec2 roots_0(float c0_1, float c1_1, float c2_1)
{
    float a_3 = c0_1 - 2.0 * c1_1 + c2_1;
    float b_2 = c0_1 - c1_1;
    if((abs(a_3)) < 0.0000152587890625)
    {
        float _S9;
        if(b_2 == 0.0)
        {
            _S9 = 0.0;
        }
        else
        {
            _S9 = c0_1 * 0.5 / b_2;
        }
        return vec2(_S9);
    }
    float d_1 = sqrt(max(b_2 * b_2 - a_3 * c0_1, 0.0));
    return vec2(b_2 - d_1, b_2 + d_1) / a_3;
}

float alongCurve_0(float c0_2, float c1_2, float c2_2, float t_2)
{
    return ((c0_2 - 2.0 * c1_2 + c2_2) * t_2 - 2.0 * (c0_2 - c1_2)) * t_2 + c0_2;
}

vec2 rayThrough_0(vec3 c_0, vec3 l_0, float weight_0)
{
    float _S10 = c_0.x;
    float _S11 = c_0.y;
    float _S12 = c_0.z;
    uint across_0 = crossing_0(_S10, _S11, _S12);
    if(across_0 == 0U)
    {
        return vec2(0.0, weight_0);
    }
    vec2 t_3 = roots_0(_S10, _S11, _S12);
    float _S13;
    float winding_0;
    if((across_0 & 1U) != 0U)
    {
        float at_2 = alongCurve_0(l_0.x, l_0.y, l_0.z, t_3.x);
        float _S14 = clamp(at_2 + 0.5, 0.0, 1.0);
        _S13 = max(weight_0, clamp(1.0 - abs(at_2) * 2.0, 0.0, 1.0));
        winding_0 = _S14;
    }
    else
    {
        _S13 = weight_0;
        winding_0 = 0.0;
    }
    if(across_0 > 1U)
    {
        float at_3 = alongCurve_0(l_0.x, l_0.y, l_0.z, t_3.y);
        float winding_1 = winding_0 - clamp(at_3 + 0.5, 0.0, 1.0);
        _S13 = max(_S13, clamp(1.0 - abs(at_3) * 2.0, 0.0, 1.0));
        winding_0 = winding_1;
    }
    else
    {
    }
    return vec2(winding_0, _S13);
}

uint BufferedShape_data_get_0(BufferedShape_0 this_7)
{
    return this_7.shape_0.data_0.x;
}

vec4 BufferedShape_texel_0(uint data_1, int i_0)
{
    uint _S15 = data_1 + 16U * uint(i_0);
    return uintBitsToFloat(uvec4(scene_1._data[uint(_S15 / 4U)], scene_1._data[uint((_S15 + 4U) / 4U)], scene_1._data[uint((_S15 + 8U) / 4U)], scene_1._data[uint((_S15 + 12U) / 4U)]));
}

vec4 shadePath_0(BufferedShape_0 shape_5, vec2 p_3)
{
    int _S16 = int(BufferedShape_a_get_0(shape_5).y);
    uint _S17 = BufferedShape_data_get_0(shape_5);
    const vec2 _S18 = vec2(0.0);
    vec2 x_0 = _S18;
    vec2 y_0 = _S18;
    int c_1 = 0;
    for(;;)
    {
        if(c_1 < _S16)
        {
        }
        else
        {
            break;
        }
        int _S19 = 2 * c_1;
        vec4 head_0 = BufferedShape_texel_0(_S17, _S19) - p_3.xyxy;
        vec2 tail_0 = BufferedShape_texel_0(_S17, _S19 + 1).xy - p_3;
        vec3 xs_0 = vec3(head_0.xz, tail_0.x);
        vec3 ys_0 = vec3(head_0.yw, tail_0.y);
        vec2 across_1 = rayThrough_0(ys_0, xs_0, x_0.y);
        vec2 down_0 = rayThrough_0(xs_0, ys_0, y_0.y);
        vec2 _S20 = vec2(x_0.x + across_1.x, across_1.y);
        vec2 _S21 = vec2(y_0.x - down_0.x, down_0.y);
        int _S22 = c_1 + 1;
        x_0 = _S20;
        y_0 = _S21;
        c_1 = _S22;
    }
    float _S23 = x_0.x;
    float _S24 = x_0.y;
    float _S25 = y_0.x;
    float _S26 = y_0.y;
    return fillAt_0(shape_5, p_3) * clamp(max(abs(_S23 * _S24 + _S25 * _S26) / max(_S24 + _S26, 0.0000152587890625), min(abs(_S23), abs(_S25))), 0.0, 1.0);
}

vec2 filtered_0(vec2 q_1, vec2 texels_0, vec2 pixelsPerTexel_0, float mode_0)
{
    if(mode_0 < 0.5)
    {
        return q_1;
    }
    vec2 inside_0 = floor(q_1);
    if(mode_0 < 1.5)
    {
        return inside_0 + 0.5;
    }
    vec2 edge_0 = floor(q_1 + 0.5);
    return clamp(edge_0 - 0.5 + clamp((q_1 - edge_0) * pixelsPerTexel_0 + 0.5, vec2(0.0), vec2(1.0)), vec2(0.5), texels_0 - 0.5);
}

vec4 shadeBitmap_0(BufferedShape_0 shape_6, vec2 p_4)
{
    vec4 a_4 = BufferedShape_a_get_0(shape_6);
    vec4 b_3 = BufferedShape_b_get_0(shape_6);
    vec4 at_4 = BufferedShape_colour_at_get_0(shape_6);
    float _S27 = b_3.x;
    float mask_0;
    if(_S27 > 0.0)
    {
        vec2 _S28 = a_4.zw * 0.5;
        mask_0 = coverage_0(roundBox_0(p_4 - a_4.xy - _S28, _S28, _S27));
    }
    else
    {
        mask_0 = 1.0;
    }
    vec2 _S29 = a_4.zw;
    vec2 _S30 = b_3.yz;
    return BufferedShape_sampleImage_0(shape_6, mix(at_4.xy, at_4.zw, filtered_0((p_4 - a_4.xy) / _S29 * _S30, _S30, _S29 / _S30, b_3.w) / _S30)) * BufferedShape_first_get_0(shape_6) * mask_0;
}

float segment_0(vec2 at_5, vec2 from_0, vec2 to_0)
{
    vec2 along_1 = to_0 - from_0;
    vec2 _S31 = at_5 - from_0;
    return length(_S31 - along_1 * clamp(dot(_S31, along_1) / max(dot(along_1, along_1), 9.99999997475242708e-07), 0.0, 1.0));
}

vec4 over_0(vec4 top_0, vec4 below_0)
{
    return top_0 + below_0 * (1.0 - top_0.w);
}

vec4 BufferedShape_second_get_0(BufferedShape_0 this_8)
{
    return this_8.shape_0.second_0;
}

vec4 shadeGraph_0(BufferedShape_0 shape_7, vec2 p_5)
{
    vec4 a_5 = BufferedShape_a_get_0(shape_7);
    vec2 b_4 = BufferedShape_b_get_0(shape_7).xy;
    int last_0 = int(a_5.z) - 2;
    if(last_0 < 0)
    {
        return vec4(0.0);
    }
    uint data_2 = BufferedShape_data_get_0(shape_7);
    float _S32 = p_5.x;
    float _S33 = a_5.x;
    float _S34 = a_5.y;
    float steps_0 = (_S32 - _S33) / _S34;
    int i_1;
    if(steps_0 > 0.0)
    {
        i_1 = min(int(min(steps_0, float(last_0))), last_0);
    }
    else
    {
        i_1 = 0;
    }
    float d_2 = 1.0e+09;
    int k_0 = -1;
    for(;;)
    {
        if(k_0 <= 1)
        {
        }
        else
        {
            break;
        }
        int s_0 = clamp(i_1 + k_0, 0, last_0);
        float _S35 = min(d_2, segment_0(p_5, BufferedShape_texel_0(data_2, s_0).xy, BufferedShape_texel_0(data_2, s_0 + 1).xy));
        int _S36 = k_0 + 1;
        d_2 = _S35;
        k_0 = _S36;
    }
    vec4 line_0 = BufferedShape_first_get_0(shape_7) * coverage_0(d_2 - a_5.w);
    if((b_4.y) <= 0.5)
    {
        return line_0;
    }
    vec2 left_0 = BufferedShape_texel_0(data_2, i_1).xy;
    vec2 right_0 = BufferedShape_texel_0(data_2, i_1 + 1).xy;
    float _S37 = left_0.x;
    float _S38 = right_0.x;
    float _S39 = p_5.y;
    return over_0(line_0, BufferedShape_second_get_0(shape_7) * (coverage_0(mix(left_0.y, right_0.y, (clamp(_S32, _S37, _S38) - _S37) / max(_S38 - _S37, 9.99999997475242708e-07)) - _S39) * coverage_0(_S39 - b_4.x) * coverage_0(_S33 - _S32) * coverage_0(_S32 - (_S33 + _S34 * float(last_0 + 1)))));
}

float floorMod_0(float x_1, float y_1)
{
    return x_1 - y_1 * floor(x_1 / y_1);
}

vec4 shadeArc_0(BufferedShape_0 shape_8, vec2 p_6)
{
    vec4 a_6 = BufferedShape_a_get_0(shape_8);
    vec2 b_5 = BufferedShape_b_get_0(shape_8).xy;
    vec2 at_6 = p_6 - a_6.xy;
    float angle_0 = (atan((at_6.x),(- at_6.y)));
    float _S40 = b_5.y;
    bool _S41;
    if(_S40 >= 6.28318548202514648)
    {
        _S41 = true;
    }
    else
    {
        _S41 = (floorMod_0(angle_0 - b_5.x, 6.28318548202514648)) <= _S40;
    }
    float d_3;
    if(_S41)
    {
        d_3 = abs(length(at_6) - a_6.z);
    }
    else
    {
        float _S42 = a_6.z;
        float _S43 = b_5.x;
        float _S44 = _S43 + _S40;
        d_3 = min(length(at_6 - _S42 * vec2(sin(_S43), - cos(_S43))), length(at_6 - _S42 * vec2(sin(_S44), - cos(_S44))));
    }
    return BufferedShape_first_get_0(shape_8) * coverage_0(d_3 - a_6.w);
}

vec4 shadeRect_0(BufferedShape_0 shape_9, vec2 p_7)
{
    vec4 a_7 = BufferedShape_a_get_0(shape_9);
    vec2 b_6 = BufferedShape_b_get_0(shape_9).xy;
    float d_4 = roundBox_0(p_7 - a_7.xy, a_7.zw, b_6.x);
    vec4 fill_0 = fillAt_0(shape_9, p_7) * coverage_0(d_4);
    float _S45 = b_6.y;
    if(_S45 <= 0.0)
    {
        return fill_0;
    }
    return over_0(BufferedShape_second_get_0(shape_9) * coverage_0(abs(d_4) - _S45 * 0.5), fill_0);
}

uint BufferedShape_kind_get_0(BufferedShape_0 this_9)
{
    return this_9.shape_0.kind_0;
}

vec4 shade_0(BufferedShape_0 shape_10, vec2 p_8)
{
    switch(BufferedShape_kind_get_0(shape_10))
    {
    case 0U:
        {
            return shadeRect_0(shape_10, p_8);
        }
    case 1U:
        {
            return shadeArc_0(shape_10, p_8);
        }
    case 2U:
        {
            return shadeGraph_0(shape_10, p_8);
        }
    case 3U:
        {
            return shadeBitmap_0(shape_10, p_8);
        }
    case 4U:
        {
            return shadePath_0(shape_10, p_8);
        }
    case 5U:
        {
            return shadeShadow_0(shape_10, p_8);
        }
    case 6U:
        {
            return shadeLayer_0(shape_10, p_8);
        }
    default:
        {
            return vec4(0.0);
        }
    }
}

layout(location = 0)
out vec4 entryPointParam_fragmentMain_0;

layout(location = 0)
in vec2 in_p_0;

flat layout(location = 1)
in uint in_shape_0;

void main()
{
    uint _S46 = in_shape_0 * 160U;
    SceneShape_0 _S47 = { vec4(scene_0._data[uint(_S46 / 4U)], scene_0._data[uint((_S46 + 4U) / 4U)], scene_0._data[uint((_S46 + 8U) / 4U)], scene_0._data[uint((_S46 + 12U) / 4U)]), vec4(scene_0._data[uint((_S46 + 16U) / 4U)], scene_0._data[uint((_S46 + 20U) / 4U)], scene_0._data[uint((_S46 + 24U) / 4U)], scene_0._data[uint((_S46 + 28U) / 4U)]), vec2(scene_0._data[uint((_S46 + 32U) / 4U)], scene_0._data[uint((_S46 + 36U) / 4U)]), scene_1._data[uint((_S46 + 40U) / 4U)], scene_1._data[uint((_S46 + 44U) / 4U)], vec4(scene_0._data[uint((_S46 + 48U) / 4U)], scene_0._data[uint((_S46 + 52U) / 4U)], scene_0._data[uint((_S46 + 56U) / 4U)], scene_0._data[uint((_S46 + 60U) / 4U)]), vec4(scene_0._data[uint((_S46 + 64U) / 4U)], scene_0._data[uint((_S46 + 68U) / 4U)], scene_0._data[uint((_S46 + 72U) / 4U)], scene_0._data[uint((_S46 + 76U) / 4U)]), vec4(scene_0._data[uint((_S46 + 80U) / 4U)], scene_0._data[uint((_S46 + 84U) / 4U)], scene_0._data[uint((_S46 + 88U) / 4U)], scene_0._data[uint((_S46 + 92U) / 4U)]), vec4(scene_0._data[uint((_S46 + 96U) / 4U)], scene_0._data[uint((_S46 + 100U) / 4U)], scene_0._data[uint((_S46 + 104U) / 4U)], scene_0._data[uint((_S46 + 108U) / 4U)]), vec4(scene_0._data[uint((_S46 + 112U) / 4U)], scene_0._data[uint((_S46 + 116U) / 4U)], scene_0._data[uint((_S46 + 120U) / 4U)], scene_0._data[uint((_S46 + 124U) / 4U)]), vec4(scene_0._data[uint((_S46 + 128U) / 4U)], scene_0._data[uint((_S46 + 132U) / 4U)], scene_0._data[uint((_S46 + 136U) / 4U)], scene_0._data[uint((_S46 + 140U) / 4U)]), uvec2(scene_1._data[uint((_S46 + 144U) / 4U)], scene_1._data[uint((_S46 + 148U) / 4U)]), scene_1._data[uint((_S46 + 152U) / 4U)], scene_1._data[uint((_S46 + 156U) / 4U)] };
    entryPointParam_fragmentMain_0 = shade_0(BufferedShape_x24init_0(_S47), in_p_0);
    return;
}

