//! What our own driver draws a widget scene from, worked out without a GPU: the shapes and their data,
//! the texture table, what to upload, and a pass for each group layer and then the picture.

use super::*;
use crate::atlas::{Packer, Spot, with_margin};
use crate::gpu_shape::GpuShape;

/// Transparent texels round each picture in the atlas
const MARGIN: u32 = 1;

/// One entry in the texture table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Image {
    /// Always the first
    Atlas,
    /// Too big for the atlas. The painter keeps it by key until `Plan::dropped` says to let it go.
    Own { key: u64, size: (u32, u32) },
    /// A group's, as big as the scene. Its pass comes before any that sample it.
    Layer,
}

/// Premultiplied RGBA8 to copy in before any pass, row by row
pub struct Upload {
    pub into: Destination,
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    /// With its top left here
    Atlas { x: u32, y: u32 },
    Own { key: u64 },
}

/// Clears all of its target to transparent, then draws shapes into it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    /// The layer's entry in the texture table, or `None` for the picture, which comes last
    pub layer: Option<usize>,
    pub turned: bool,
    /// `None` if it only clears
    pub draw: Option<PassShapes>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassShapes {
    pub first: usize,
    /// At least 1
    pub count: usize,
    /// x, y, width and height, inside the target, and never empty
    pub scissor: [u32; 4],
}

pub struct Plan {
    pub area: (u32, u32),
    /// Their `data` is in bytes from the first shape, or 0 for none. The GPU needs addresses.
    pub shapes: Vec<GpuShape>,
    /// Float4s, straight after the shapes
    pub data: Vec<f32>,
    pub images: Vec<Image>,
    pub uploads: Vec<Upload>,
    pub passes: Vec<Pass>,
    /// `Own` images to let go of
    pub dropped: Vec<u64>,
}

/// Plans scenes one after another, remembering what the painter already has. It can reuse atlas space
/// its last plan didn't read, so that plan's jobs must finish before this one's uploads start.
pub struct Planner {
    colours: Packer,
    /// The frame each `Own` image was last used in
    own: HashMap<u64, u64>,
    frame: u64,
}

impl Default for Planner {
    fn default() -> Self {
        Self::with_colour_atlas(COLOUR_ATLAS)
    }
}

impl Planner {

    pub(super) fn with_colour_atlas(size: (u32, u32)) -> Self {
        Self { colours: Packer::new(size, MARGIN), own: HashMap::new(), frame: 0 }
    }

    pub fn atlas_size(&self) -> (u32, u32) {
        self.colours.size()
    }

    /// Plans `shapes` with their own pixels starting at `origin`. `turned`: the picture is drawn a half
    /// turn round, for a panel mounted upside down.
    pub fn plan(&mut self, shapes: &[Shape], origin: (f32, f32), area: (u32, u32), turned: bool) -> Plan {
        self.frame += 1;
        let keep_since = self.frame.saturating_sub(KEEP_UNUSED_FRAMES);
        self.colours.let_go_before(keep_since);
        let dropped = self.own.extract_if(|_, used| *used < keep_since).map(|(key, _)| key).collect();

        let mut planning = Planning {
            planner: self,
            origin,
            data_starts: Vec::new(),
            layers: HashMap::new(),
            plan: Plan { area, shapes: Vec::new(), data: Vec::new(), images: vec![Image::Atlas], uploads: Vec::new(), passes: Vec::new(), dropped },
        };
        planning.layers(shapes);
        planning.pass(shapes, None, [0, 0, area.0 as i32, area.1 as i32], turned);
        planning.finish()
    }
}

/// A group's layer, and where the group goes
struct PlannedLayer {
    image: usize,
    source: Area,
    group: Area,
    effect: Effect,
}

struct Planning<'a> {
    planner: &'a mut Planner,
    origin: (f32, f32),
    plan: Plan,
    /// For each shape, the float4 its data starts at
    data_starts: Vec<Option<usize>>,
    /// By the address of the group's shape
    layers: HashMap<usize, PlannedLayer>,
}

impl Planning<'_> {
    /// Passes for the groups in `shapes`, innermost first.
    fn layers(&mut self, shapes: &[Shape]) {
        for shape in shapes {
            let Shape::Group { area, effect, shapes: inside } = shape else { continue };
            self.layers(inside);
            let Some(boxes) = layer_boxes(inside, *area, *effect, self.origin, self.plan.area) else { continue };
            let image = self.image(Image::Layer);
            self.pass(inside, Some(image), boxes.drawn_in, false);
            let layer = PlannedLayer { image, source: boxes.source, group: boxes.group, effect: *effect };
            self.layers.insert(std::ptr::from_ref(shape) as usize, layer);
        }
    }

    fn pass(&mut self, shapes: &[Shape], layer: Option<usize>, drawn_in: [i32; 4], turned: bool) {
        let first = self.plan.shapes.len();
        let scissor = inside(drawn_in, self.plan.area);
        if scissor.is_some() {
            for shape in shapes {
                self.shape(shape);
            }
        }
        let count = self.plan.shapes.len() - first;
        let draw = scissor.filter(|_| count > 0).map(|scissor| PassShapes { first, count, scissor });
        self.plan.passes.push(Pass { layer, turned, draw });
    }

    fn shape(&mut self, shape: &Shape) {
        if let Shape::Group { .. } = shape {
            let Some(layer) = self.layers.get(&(std::ptr::from_ref(shape) as usize)) else { return };
            let placed = placed_layer(layer, self.plan.area);
            self.push(placed, None);
            return;
        }
        let Some((mut draw, needs)) = ShapePainter::prepare(shape, self.origin) else { return };
        let mut image = 0;
        if let Some(bitmap) = &needs.bitmap {
            let key = key_of(Data::Bitmap, &bitmap.key.to_le_bytes());
            let (index, at, size) = self.place(key, (bitmap.width, bitmap.height), &bitmap.rgba);
            draw.colour_at = corners(at, size);
            image = index;
        }
        if let Some(ramp) = &needs.ramp {
            let (index, at, size) = self.place(key_of(Data::Ramp, ramp), (RAMP_SAMPLES as u32, 1), ramp);
            draw.colour_at = ramp_ends(at, size);
            image = index;
        }
        let start = needs.data.map(|(_, texels)| {
            let start = self.plan.data.len() / 4;
            self.plan.data.extend(texels);
            start
        });
        self.push(gpu_shape(&draw, (0.0, 0.0), [1.0, 0.0, 0.0, 1.0], image), start);
    }

    fn push(&mut self, shape: GpuShape, data_start: Option<usize>) {
        self.plan.shapes.push(shape);
        self.data_starts.push(data_start);
    }

    /// The image colour data `key` is in, where it is there, and that image's size.
    fn place(&mut self, key: u64, size: (u32, u32), rgba: &[u8]) -> (usize, [u32; 4], (u32, u32)) {
        let frame = self.planner.frame;
        // Once it has an image of its own, it stays there while it's in use
        if !self.planner.own.contains_key(&key)
            && let Some(spot) = self.planner.colours.place(key, size, frame)
        {
            let at = match spot {
                Spot::Kept(at) => at,
                Spot::New(at) => {
                    let rgba = with_margin(rgba, size, MARGIN, 4);
                    let into = Destination::Atlas { x: at[0] - MARGIN, y: at[1] - MARGIN };
                    let size = (size.0 + 2 * MARGIN, size.1 + 2 * MARGIN);
                    self.plan.uploads.push(Upload { into, size, rgba });
                    at
                }
            };
            return (0, at, self.planner.colours.size());
        }
        if self.planner.own.insert(key, frame).is_none() {
            self.plan.uploads.push(Upload { into: Destination::Own { key }, size, rgba: rgba.to_vec() });
        }
        let own = Image::Own { key, size };
        let index = self.plan.images.iter().position(|image| *image == own);
        let index = index.unwrap_or_else(|| self.image(own));
        (index, [0, 0, size.0, size.1], size)
    }

    fn image(&mut self, image: Image) -> usize {
        self.plan.images.push(image);
        self.plan.images.len() - 1
    }

    fn finish(self) -> Plan {
        let Self { mut plan, data_starts, .. } = self;
        let data_at = plan.shapes.len() * size_of::<GpuShape>();
        for (shape, start) in plan.shapes.iter_mut().zip(data_starts) {
            shape.data = start.map_or(0, |start| (data_at + start * 16) as u64);
        }
        plan
    }
}

/// `drawn_in` cut to the target, as GL does with scissors but our driver doesn't; `None` if none is left
fn inside([x, y, w, h]: [i32; 4], (width, height): (u32, u32)) -> Option<[u32; 4]> {
    let (left, top) = (x.max(0), y.max(0));
    let (right, bottom) = ((x + w).min(width as i32), (y + h).min(height as i32));
    (left < right && top < bottom).then(|| [left, top, right - left, bottom - top].map(|side| side as u32))
}

fn placed_layer(layer: &PlannedLayer, area: (u32, u32)) -> GpuShape {
    let PlannedLayer { image, source, group, effect } = *layer;
    // Turned and scaled about 0, a unit step is an axis
    let about_zero = Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    let (x, y) = (effect.place(about_zero, (1.0, 0.0)), effect.place(about_zero, (0.0, 1.0)));
    let origin = effect.place(group, (0.0, 0.0));
    gpu_shape(&layer_draw(source, area, effect), origin, [x.0, x.1, y.0, y.1], image)
}

fn gpu_shape(draw: &Draw, origin: (f32, f32), axes: [f32; 4], image: usize) -> GpuShape {
    GpuShape {
        local: draw.quad,
        axes,
        origin: [origin.0, origin.1],
        kind: draw.kind,
        paint_kind: draw.paint_kind,
        a: draw.a,
        b: draw.b,
        first: draw.first,
        second: draw.second,
        paint: draw.paint,
        colour_at: draw.colour_at,
        data: 0,
        image: image as u32,
        padding: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: (u32, u32) = (100, 100);

    fn bitmap(key: u64, (width, height): (u32, u32)) -> Shape {
        let rgba = vec![255; (width * height * 4) as usize];
        let area = Area { x: 0.0, y: 0.0, w: width as f32, h: height as f32 };
        Shape::Bitmap { bitmap: Arc::new(Bitmap { key, width, height, rgba }), area, radius: 0.0, smooth: true, clip: None }
    }

    fn group(area: Area, clip: bool, shapes: Vec<Shape>) -> Shape {
        Shape::Group { area, effect: Effect { alpha: 0.5, rotate: 30.0, scale: 1.5, clip }, shapes }
    }

    fn plan(planner: &mut Planner, shapes: &[Shape]) -> Plan {
        planner.plan(shapes, (0.0, 0.0), AREA, false)
    }

    #[test]
    fn pictures_are_uploaded_once() {
        let mut planner = Planner::with_colour_atlas((32, 32));
        let shapes = [bitmap(1, (8, 8)), bitmap(2, (64, 64)), bitmap(1, (8, 8)), bitmap(2, (64, 64))];
        let first = plan(&mut planner, &shapes);
        assert_eq!(first.uploads.len(), 2);
        assert_eq!(first.images.len(), 2);
        assert!(matches!(first.images[1], Image::Own { size: (64, 64), .. }));
        assert_eq!(first.shapes.iter().map(|shape| shape.image).collect::<Vec<_>>(), [0, 1, 0, 1]);

        let second = plan(&mut planner, &shapes);
        assert!(second.uploads.is_empty());
        assert_eq!(second.shapes, first.shapes);
    }

    #[test]
    fn an_unused_picture_is_let_go_and_uploaded_again_later() {
        let mut planner = Planner::with_colour_atlas((32, 32));
        let shapes = [bitmap(2, (64, 64))];
        let Destination::Own { key } = plan(&mut planner, &shapes).uploads[0].into else { panic!("it's in the atlas") };
        let dropped: Vec<u64> = (0..=KEEP_UNUSED_FRAMES).flat_map(|_| plan(&mut planner, &[]).dropped).collect();
        assert_eq!(dropped, [key]);
        assert_eq!(plan(&mut planner, &shapes).uploads.len(), 1);
    }

    #[test]
    fn layers_are_drawn_before_theyre_sampled() {
        let area = Area { x: 10.0, y: 10.0, w: 40.0, h: 40.0 };
        let inner = group(area, false, vec![bitmap(1, (20, 20))]);
        let shapes = [group(area, true, vec![inner, bitmap(1, (30, 30))]), group(area, false, Vec::new())];
        let plan = plan(&mut Planner::with_colour_atlas((64, 64)), &shapes);
        assert_eq!(plan.passes.iter().map(|pass| pass.layer).collect::<Vec<_>>(), [Some(1), Some(2), None]);

        let mut drawn = vec![0];
        for pass in &plan.passes {
            let PassShapes { first, count, .. } = pass.draw.unwrap();
            for shape in &plan.shapes[first..first + count] {
                assert!(drawn.contains(&(shape.image as usize)));
            }
            drawn.extend(pass.layer);
        }
    }

    /// The GL painter places each corner itself.
    #[test]
    fn a_layers_corners_go_where_its_effect_places_them() {
        let group = Area { x: 300.0, y: 120.0, w: 200.0, h: 90.0 };
        let source = Area { x: 290.0, y: 110.0, w: 220.0, h: 110.0 };
        for (rotate, scale) in [(0.0, 1.0), (25.0, 1.3), (-170.0, 0.4), (90.0, 2.0)] {
            let effect = Effect { alpha: 1.0, rotate, scale, clip: false };
            let GpuShape { local: [x, y, w, h], axes, origin, .. } = placed_layer(&PlannedLayer { image: 1, source, group, effect }, (1920, 1080));
            for corner in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                let ours = [0, 1].map(|i| origin[i] + axes[i] * corner.0 + axes[i + 2] * corner.1);
                let theirs = effect.place(group, corner);
                assert!((ours[0] - theirs.0).abs() < 1e-3 && (ours[1] - theirs.1).abs() < 1e-3, "{ours:?} isn't {theirs:?}");
            }
        }
    }

    #[test]
    fn a_pass_with_nothing_to_draw_only_clears() {
        let plan = plan(&mut Planner::default(), &[]);
        assert_eq!(plan.passes, [Pass { layer: None, turned: false, draw: None }]);
    }

    #[test]
    fn scissors_are_cut_to_the_target() {
        assert_eq!(inside([-5, 10, 20, 200], AREA), Some([0, 10, 15, 90]));
        assert_eq!(inside([100, 0, 10, 10], AREA), None);
        assert_eq!(inside([-10, 0, 10, 10], AREA), None);
        assert_eq!(inside([5, 5, 0, 5], AREA), None);
    }
}
