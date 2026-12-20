// The widget shader's maths, ported from crates/glassdeck-gpu/src/widgets.rs. It reads a shape only
// through IShape, so widgets.slang can read it through pointers, and desktop/widgets.slang, which the
// PC's tests run, from buffers.

#include "widget_shape.slang"

// Each field is read only when it's used, and `texel` only for the kinds that have data.
interface IShape
{
    associatedtype Data;

    property ShapeKind kind { get; }
    property PaintKind paint_kind { get; }
    property float4 a { get; }
    property float4 b { get; }
    property float4 first { get; }
    property float4 second { get; }
    property float4 paint { get; }
    property float4 colour_at { get; }
    property Data data { get; }
    static float4 texel(Data data, int i);
    float4 sampleImage(float2 uv);
}

static const float TAU = 6.28318530718;

float2 localCorner(float4 local, uint corner)
{
    float2 far = float2(
        corner == 1 || corner == 4 || corner == 5 ? 1.0 : 0.0,
        corner == 2 || corner == 3 || corner == 5 ? 1.0 : 0.0);
    return local.xy + local.zw * far;
}

// A y of -1 is the first row in memory in both: the top in Murrine, and the bottom in GL. The GL
// painter treats its first row as the top too, so neither needs a flip.
float4 clipPosition(float2 p, float2 origin, float4 axes, float2 area, uint turned)
{
    float2 position = origin + axes.xy * p.x + axes.zw * p.y;
    float2 screen = turned != 0 ? area - position : position;
    return float4(screen / area * 2.0 - 1.0, 0.0, 1.0);
}

// GLSL's mod, whose result has y's sign. fmod's has x's.
float floorMod(float x, float y)
{
    return x - y * floor(x / y);
}

float coverage(float distance)
{
    return clamp(0.5 - distance, 0.0, 1.0);
}

float4 over(float4 top, float4 below)
{
    return top + below * (1.0 - top.a);
}

float roundBox(float2 at, float2 halfSize, float radius)
{
    float2 q = abs(at) - halfSize + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float segment(float2 at, float2 from, float2 to)
{
    float2 along = to - from;
    float t = clamp(dot(at - from, along) / max(dot(along, along), 1e-6), 0.0, 1.0);
    return length(at - from - along * t);
}

// A fill's colour at `p`: `first`, or the gradient's ramp at its place along it
float4 fillAt<S : IShape>(S shape, float2 p)
{
    PaintKind kind = shape.paint_kind;
    if (kind == PaintKind.Solid)
        return shape.first;

    float4 paint = shape.paint;
    float t;
    if (kind == PaintKind.Linear)
    {
        float2 along = paint.zw - paint.xy;
        t = dot(p - paint.xy, along) / max(dot(along, along), 1e-6);
    }
    else
    {
        t = length(p - paint.xy) / max(paint.z, 1e-6);
    }
    float4 ends = shape.colour_at;
    return shape.sampleImage(lerp(ends.xy, ends.zw, clamp(t, 0.0, 1.0)));
}

// Where a quadratic with coordinates c0, c1, c2 (relative to the pixel) crosses 0, as two t values.
// A curve that's flat to within rounding can have b = 0, so it crosses anywhere.
float2 roots(float c0, float c1, float c2)
{
    float a = c0 - 2.0 * c1 + c2;
    float b = c0 - c1;
    if (abs(a) < 1.0 / 65536.0)
        return b == 0.0 ? 0.0 : c0 * 0.5 / b;
    float d = sqrt(max(b * b - a * c0, 0.0));
    return float2(b - d, b + d) / a;
}

float alongCurve(float c0, float c1, float c2, float t)
{
    float a = c0 - 2.0 * c1 + c2;
    float b = c0 - c1;
    return (a * t - 2.0 * b) * t + c0;
}

// Which of a curve's roots cross the ray, from which side of it each control point is (Lengyel's Slug)
uint crossing(float c0, float c1, float c2)
{
    uint index = (c0 > 0.0 ? 2u : 0u) + (c1 > 0.0 ? 4u : 0u) + (c2 > 0.0 ? 8u : 0u);
    return (0x2E74u >> index) & 3u;
}

// The winding a ray crosses on one curve (x), and how near the pixel its nearest crossing is (y).
// `c` is the curve's coordinates across the ray, and `l` along it.
float2 rayThrough(float3 c, float3 l, float weight)
{
    uint across = crossing(c.x, c.y, c.z);
    if (across == 0)
        return float2(0.0, weight);

    float2 t = roots(c.x, c.y, c.z);
    float winding = 0.0;
    if ((across & 1u) != 0)
    {
        float at = alongCurve(l.x, l.y, l.z, t.x);
        winding += clamp(at + 0.5, 0.0, 1.0);
        weight = max(weight, clamp(1.0 - abs(at) * 2.0, 0.0, 1.0));
    }
    if (across > 1u)
    {
        float at = alongCurve(l.x, l.y, l.z, t.y);
        winding -= clamp(at + 0.5, 0.0, 1.0);
        weight = max(weight, clamp(1.0 - abs(at) * 2.0, 0.0, 1.0));
    }
    return float2(winding, weight);
}

float4 shadeRect<S : IShape>(S shape, float2 p)
{
    float4 a = shape.a;
    float2 b = shape.b.xy;
    float d = roundBox(p - a.xy, a.zw, b.x);
    float4 fill = fillAt(shape, p) * coverage(d);
    if (b.y <= 0.0)
        return fill;
    return over(shape.second * coverage(abs(d) - b.y * 0.5), fill);
}

float4 shadeArc<S : IShape>(S shape, float2 p)
{
    float4 a = shape.a;
    float2 b = shape.b.xy;
    float2 at = p - a.xy;
    float angle = atan2(at.x, -at.y);
    float d;
    if (b.y >= TAU || floorMod(angle - b.x, TAU) <= b.y)
    {
        d = abs(length(at) - a.z);
    }
    else
    {
        float2 start = a.z * float2(sin(b.x), -cos(b.x));
        float2 end = a.z * float2(sin(b.x + b.y), -cos(b.x + b.y));
        d = min(length(at - start), length(at - end));
    }
    return shape.first * coverage(d - a.w);
}

float4 shadeGraph<S : IShape>(S shape, float2 p)
{
    float4 a = shape.a;
    float2 b = shape.b.xy;
    int last = int(a.z) - 2;
    if (last < 0)
        return 0.0;

    S.Data data = shape.data;
    // Converting a float that's NaN, or too big for an int, is undefined.
    float steps = (p.x - a.x) / a.y;
    int i = steps > 0.0 ? min(int(min(steps, float(last))), last) : 0;

    float d = 1e9;
    for (int k = -1; k <= 1; k++)
    {
        int s = clamp(i + k, 0, last);
        d = min(d, segment(p, S.texel(data, s).xy, S.texel(data, s + 1).xy));
    }
    float4 line = shape.first * coverage(d - a.w);
    if (b.y <= 0.5)
        return line;

    float2 left = S.texel(data, i).xy;
    float2 right = S.texel(data, i + 1).xy;
    float x = clamp(p.x, left.x, right.x);
    float lineY = lerp(left.y, right.y, (x - left.x) / max(right.x - left.x, 1e-6));
    float lastX = a.x + a.y * float(last + 1);
    float inside = coverage(lineY - p.y) * coverage(p.y - b.x) * coverage(a.x - p.x) * coverage(p.x - lastX);
    return over(line, shape.second * inside);
}

// Where in the bitmap's part to sample, in texels, for b.w's filter: 0 linear, 1 nearest, 2 pixel
// (nearest, with the edges between texels blended over one screen pixel). `texels` is the part's size.
float2 filtered(float2 q, float2 texels, float2 pixelsPerTexel, float mode)
{
    if (mode < 0.5)
        return q;
    float2 inside = floor(q);
    if (mode < 1.5)
        return inside + 0.5;
    float2 edge = floor(q + 0.5);
    float2 blended = edge - 0.5 + clamp((q - edge) * pixelsPerTexel + 0.5, 0.0, 1.0);
    return clamp(blended, 0.5, texels - 0.5);
}

float4 shadeBitmap<S : IShape>(S shape, float2 p)
{
    float4 a = shape.a;
    float4 b = shape.b;
    float4 at = shape.colour_at;
    float mask = b.x > 0.0 ? coverage(roundBox(p - a.xy - a.zw * 0.5, a.zw * 0.5, b.x)) : 1.0;
    float2 q = filtered((p - a.xy) / a.zw * b.yz, b.yz, a.zw / b.yz, b.w);
    return shape.sampleImage(lerp(at.xy, at.zw, q / b.yz)) * shape.first * mask;
}

// Rays from the pixel toward +x and +y count signed crossings (nonzero winding), each softened by how
// far into the pixel it lands, and are weighted by how near their nearest crossing is.
float4 shadePath<S : IShape>(S shape, float2 p)
{
    int count = int(shape.a.y);
    S.Data data = shape.data;
    float2 x = 0.0;
    float2 y = 0.0;
    for (int c = 0; c < count; c++)
    {
        float4 head = S.texel(data, 2 * c) - p.xyxy;
        float2 tail = S.texel(data, 2 * c + 1).xy - p;
        float3 xs = float3(head.xz, tail.x);
        float3 ys = float3(head.yw, tail.y);
        float2 across = rayThrough(ys, xs, x.y);
        float2 down = rayThrough(xs, ys, y.y);
        x = float2(x.x + across.x, across.y);
        y = float2(y.x - down.x, down.y);
    }
    float weighted = abs(x.x * x.y + y.x * y.y) / max(x.y + y.y, 1.0 / 65536.0);
    return fillAt(shape, p) * clamp(max(weighted, min(abs(x.x), abs(y.x))), 0.0, 1.0);
}

float4 shadeShadow<S : IShape>(S shape, float2 p)
{
    float4 a = shape.a;
    float2 b = shape.b.xy;
    float d = roundBox(p - a.xy, a.zw, b.x);
    float t = clamp(0.5 - d / max(b.y, 1e-6), 0.0, 1.0);
    return shape.first * (b.y > 0.0 ? t * t * (3.0 - 2.0 * t) : coverage(d));
}

float4 shadeLayer<S : IShape>(S shape, float2 p)
{
    float4 a = shape.a;
    float4 at = shape.colour_at;
    return shape.sampleImage(lerp(at.xy, at.zw, (p - a.xy) / a.zw)) * shape.b.x;
}

// The premultiplied colour at `p`, in the shape's own coordinates
float4 shade<S : IShape>(S shape, float2 p)
{
    switch (shape.kind)
    {
    case ShapeKind.Rect:
        return shadeRect(shape, p);
    case ShapeKind.Arc:
        return shadeArc(shape, p);
    case ShapeKind.Graph:
        return shadeGraph(shape, p);
    case ShapeKind.Bitmap:
        return shadeBitmap(shape, p);
    case ShapeKind.Path:
        return shadePath(shape, p);
    case ShapeKind.Shadow:
        return shadeShadow(shape, p);
    case ShapeKind.Layer:
        return shadeLayer(shape, p);
    default:
        return 0.0;
    }
}
