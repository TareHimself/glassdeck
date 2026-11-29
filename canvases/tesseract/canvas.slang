import glassdeck;

[Inputs]
struct Inputs {
    float xs[16];
    float ys[16];
    // 1 over each edge's length squared
    float inverses[32];
    // How bright each face is
    float faces[24];
    float2 lowest;
    float2 highest;
    half3 first;
    half3 second;
}

// The cube's faces and edges, soft enough to draw at half size.
[Target] [Scale(0.5)] [FormatRGBA16F]
Sampler2D<half4> shape;

static const float EDGE_WIDTH = 0.0045;
// How far past the cube's bounds an edge's glow still shows
static const float GLOW_REACH = 0.15;

float cross2(float2 a, float2 b) {
    return a.x * b.y - a.y * b.x;
}

// The bits of n with a 0 put in at this bit
#define GAP(n, bit) (((n) & ((1 << (bit)) - 1)) | (((n) >> (bit)) << ((bit) + 1)))
// The edge along an axis from corner k, where the axis's bit is 0. keyboard.luau numbers them the same way.
#define EDGE(axis, k) ((axis) * 8 + (((k) & ((1 << (axis)) - 1)) | (((k) >> ((axis) + 1)) << (axis))))

void addEdge(float2 q, float2 from, float2 to, float inverse, uint bit, inout float glow, inout uint left) {
    float2 ab = to - from;
    float2 aq = q - from;
    float2 apart = aq - ab * saturate(dot(aq, ab) * inverse);
    glow += EDGE_WIDTH * EDGE_WIDTH / (EDGE_WIDTH * EDGE_WIDTH + dot(apart, apart));
    if (cross2(ab, aq) >= 0.0) left |= bit;
}

// q is inside, wound either way, if it's on the same side of all four edges going round. Two of them
// point backwards.
void addFace(uint left, uint forwards, uint backwards, float light, float second, inout float2 colors) {
    uint edges = forwards | backwards;
    uint sides = (left ^ forwards) & edges;
    if (sides == 0 || sides == edges) colors += light * float2(1.0 - second, second);
}

// Written out, not looped, so that every index is a constant.
#define ADD_EDGE(axis, n) addEdge(q, float2(i.xs[GAP(n, axis)], i.ys[GAP(n, axis)]), \
    float2(i.xs[GAP(n, axis) | (1 << (axis))], i.ys[GAP(n, axis) | (1 << (axis))]), \
    i.inverses[(axis) * 8 + (n)], 1u << ((axis) * 8 + (n)), glow, left);
#define ADD_EDGES(axis) ADD_EDGE(axis, 0) ADD_EDGE(axis, 1) ADD_EDGE(axis, 2) ADD_EDGE(axis, 3) \
    ADD_EDGE(axis, 4) ADD_EDGE(axis, 5) ADD_EDGE(axis, 6) ADD_EDGE(axis, 7)

#define ADD_FACE(plane, a, b, n, k) addFace(left, \
    (1u << EDGE(a, k)) | (1u << EDGE(b, (k) | (1 << (a)))), (1u << EDGE(a, (k) | (1 << (b)))) | (1u << EDGE(b, k)), \
    i.faces[(plane) * 4 + (n)], float(plane) / 5.0, colors);
#define ADD_FACES(plane, a, b) ADD_FACE(plane, a, b, 0, GAP(GAP(0, a), b)) ADD_FACE(plane, a, b, 1, GAP(GAP(1, a), b)) \
    ADD_FACE(plane, a, b, 2, GAP(GAP(2, a), b)) ADD_FACE(plane, a, b, 3, GAP(GAP(3, a), b))

[Pass(0)] [Writes("shape")]
half4 draw(Pixel p, Inputs i) {
    float aspect = frame.resolution.x / frame.resolution.y;
    float2 q = float2((p.uv.x * 2.0 - 1.0) * aspect, 1.0 - p.uv.y * 2.0);
    // Most of the screen is empty: only pixels near the cube look at its faces and edges.
    if (any(q < i.lowest - GLOW_REACH) || any(q > i.highest + GLOW_REACH)) return half4(0.0h, 0.0h, 0.0h, 1.0h);

    // Edges: corners one bit apart, glowing without exp. Each also sets its bit if q is on its left.
    float glow = 0.0;
    uint left = 0;
    ADD_EDGES(0)
    ADD_EDGES(1)
    ADD_EDGES(2)
    ADD_EDGES(3)

    // Faces: each pair of axes spans 4 squares, one for each setting of the other two. Glass, so
    // they add up where they overlap; nearer ones a little brighter.
    float2 colors = 0.0;
    ADD_FACES(0, 0, 1)
    ADD_FACES(1, 0, 2)
    ADD_FACES(2, 0, 3)
    ADD_FACES(3, 1, 2)
    ADD_FACES(4, 1, 3)
    ADD_FACES(5, 2, 3)
    half3 c = i.first * half(colors.x) + i.second * half(colors.y);

    c += lerp(half3(0.85h, 0.95h, 1.0h), i.first, 0.35h) * half(glow * 0.55);
    return half4(c, 1.0h);
}

[Canvas]
half4 show(Pixel p, Inputs i) {
    float2 d = p.uv - 0.5;
    half vignette = half(1.0 - 0.9 * dot(d, d));
    half3 ground = lerp(half3(0.02h, 0.05h, 0.08h), half3(0.03h, 0.03h, 0.09h), half(p.uv.y)) * vignette;
    half3 c = ground + shape.Sample(p.uv).rgb;
    c = c / (half3(1.0h) + c * 0.5h);
    return half4(dither(c, p), 1);
}
