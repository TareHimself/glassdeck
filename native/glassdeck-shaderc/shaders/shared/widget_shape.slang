// What the widget painter gives the widget shader. crates/glassdeck-gpu/src/gpu_shape.rs has the same
// structs, and run.sh checks they match.

enum ShapeKind : uint
{
    Rect = 0,
    Arc = 1,
    Graph = 2,
    Bitmap = 3,
    Path = 4,
    Shadow = 5,
    Layer = 6,
};

enum PaintKind : uint
{
    Solid = 0,
    Linear = 1,
    Radial = 2,
};

// One quad. `a`, `b`, `first` and `second` mean what they do for its kind in widgets.rs. Colours are
// premultiplied.
struct Shape
{
    // Its quad, as x, y, width and height in its own coordinates
    float4 local;
    // How far on screen one step along its own x axis (xy) and y axis (zw) goes
    float4 axes;
    // Where its own (0, 0) is on screen, in the widget area's pixels
    float2 origin;
    ShapeKind kind;
    PaintKind paint_kind;
    float4 a;
    float4 b;
    float4 first;
    float4 second;
    // A linear gradient's two ends, or a radial one's centre and radius
    float4 paint;
    // Where its colour data is, from 0 to 1 across `image`: a picture's corners, or a ramp's first and
    // last samples
    float4 colour_at;
    // Graph points, or path curves, two to a curve
    float4* data;
    // Its entry in the texture table
    uint image;
    uint padding;
};

// Vertices 6n to 6n + 5 are shape n's quad, as two triangles.
struct WidgetRoot
{
    Shape* shapes;
    // The widget area's size in pixels
    float2 area;
    // 1 to draw it half a turn round, for a panel mounted upside down
    uint turned;
    uint padding;
};
