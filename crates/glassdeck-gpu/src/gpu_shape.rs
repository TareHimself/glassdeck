//! What the widget painter gives the widget shader on our own driver. It's laid out as in
//! `native/glassdeck-shaderc/shaders/shared/widget_shape.slang`, which also says what each field is.

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rect = 0,
    Arc = 1,
    Graph = 2,
    Bitmap = 3,
    Path = 4,
    Shadow = 5,
    Layer = 6,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintKind {
    Solid = 0,
    Linear = 1,
    Radial = 2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuShape {
    pub local: [f32; 4],
    pub axes: [f32; 4],
    pub origin: [f32; 2],
    pub kind: ShapeKind,
    pub paint_kind: PaintKind,
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub first: [f32; 4],
    pub second: [f32; 4],
    pub paint: [f32; 4],
    pub colour_at: [f32; 4],
    /// A GPU address
    pub data: u64,
    pub image: u32,
    pub padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidgetRoot {
    /// The GPU address of the first `GpuShape`
    pub shapes: u64,
    pub area: [f32; 2],
    pub turned: u32,
    pub padding: u32,
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    #[test]
    fn the_layouts_match_the_shaders() {
        macro_rules! layout {
            ($name:literal, $type:ty, $size:expr, $($field:ident),+) => {
                [$(format!(concat!($name, ".", stringify!($field), " {}"), offset_of!($type, $field))),+]
                    .into_iter()
                    .chain([format!("{} {}", $name, $size)])
            };
        }
        // No pointer to a root, so the shader's layout has no size for it.
        let root = layout!("WidgetRoot", WidgetRoot, "-", shapes, area, turned, padding);
        let shape = layout!(
            "Shape",
            GpuShape,
            size_of::<GpuShape>(),
            local,
            axes,
            origin,
            kind,
            paint_kind,
            a,
            b,
            first,
            second,
            paint,
            colour_at,
            data,
            image,
            padding
        );
        let ours: Vec<String> = root.chain(shape).collect();
        let shaders = include_str!("../../../native/glassdeck-shaderc/compiled/layout.txt");
        assert_eq!(ours, shaders.lines().collect::<Vec<_>>());
        assert_eq!(size_of::<WidgetRoot>(), 24);
    }
}
