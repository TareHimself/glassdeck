//! What Murrine draws widgets' scenes from, worked out without a GPU: the shapes and their data,
//! the texture table, what to upload, and a pass for each group layer and then each part of the
//! picture that's redrawn.

use super::rect::Rect;
use super::*;
use crate::atlas::{Packer, Spot, with_margin};
use crate::gpu_shape::GpuShape;

/// Transparent texels round each picture in the atlas
const MARGIN: u32 = 1;
/// Cleared pixels past what a layer holds, as layers are reused and filtering can reach that far
const LAYER_BORDER: i32 = 1;

/// A widget's shapes, and where they go in the picture before it's turned
#[derive(Clone, Copy, Debug)]
pub struct Scene<'a> {
    pub shapes: &'a [Shape],
    /// Where its own pixels start
    pub origin: (f32, f32),
    /// Only pixels in here change.
    pub clip: Rect,
}

/// One entry in the texture table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Image {
    /// Always the first
    Atlas,
    /// Too big for the atlas, or ASTC. The painter keeps it by key until `Plan::dropped` says to let it go.
    Own { key: u64, size: (u32, u32), astc: bool },
    /// A group's, as big as the picture. Its pass comes before any that sample it.
    Layer,
}

/// Premultiplied pixels to copy in before any pass. The atlas only takes RGBA.
pub struct Upload {
    pub into: Destination,
    pub size: (u32, u32),
    pub pixels: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    /// With its top left here
    Atlas { x: u32, y: u32 },
    Own { key: u64 },
}

/// Clears an area of its target to transparent, then draws shapes into it. Nothing outside changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    /// The layer's entry in the texture table, or `None` for the picture, whose passes come last
    pub layer: Option<usize>,
    /// In the target, so already turned if the pass is
    pub area: Rect,
    pub turned: bool,
    /// In order, so later ones go on top. With none, it only clears.
    pub draws: Vec<PassShapes>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassShapes {
    pub first: usize,
    /// At least 1
    pub count: usize,
    /// In the target, but it can reach past the pass's area, which cuts it off too
    pub scissor: Rect,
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
    /// `Own` images the next plan drops
    forgotten: Vec<u64>,
    frame: u64,
}

impl Default for Planner {
    fn default() -> Self {
        Self::with_colour_atlas(COLOUR_ATLAS)
    }
}

impl Planner {
    pub(super) fn with_colour_atlas(size: (u32, u32)) -> Self {
        Self { colours: Packer::new(size, MARGIN), own: HashMap::new(), forgotten: Vec::new(), frame: 0 }
    }

    pub fn atlas_size(&self) -> (u32, u32) {
        self.colours.size()
    }

    /// Lets go of bitmaps that won't be drawn again, by their own keys.
    pub fn forget(&mut self, bitmaps: &[u64]) {
        for key in bitmaps.iter().map(|&bitmap| bitmap_key(bitmap)) {
            self.colours.forget(key);
            if self.own.remove(&key).is_some() {
                self.forgotten.push(key);
            }
        }
    }

    /// Plans to redraw `parts` of a picture of size `area`, each with all of `scenes` in it, in order.
    /// Both are as they are before the picture is turned. `turned`: it's drawn a half turn round, for a
    /// panel mounted upside down.
    pub fn plan(&mut self, scenes: &[Scene], parts: &[Rect], area: (u32, u32), turned: bool) -> Plan {
        self.frame += 1;
        let keep_since = self.frame.saturating_sub(KEEP_UNUSED_FRAMES);
        self.colours.let_go_before(keep_since);
        let mut dropped = std::mem::take(&mut self.forgotten);
        dropped.extend(self.own.extract_if(|_, used| *used < keep_since).map(|(key, _)| key));

        let mut planning = Planning {
            planner: self,
            origin: (0.0, 0.0),
            data_starts: Vec::new(),
            layers: HashMap::new(),
            plan: Plan { area, shapes: Vec::new(), data: Vec::new(), images: vec![Image::Atlas], uploads: Vec::new(), passes: Vec::new(), dropped },
        };
        let planned: Vec<_> = scenes
            .iter()
            .filter(|scene| parts.iter().any(|part| part.intersection(scene.clip).is_some()))
            .map(|scene| (scene.clip, planning.scene(scene)))
            .collect();
        let place = |rect: Rect| if turned { rect.turned(area) } else { rect };
        for &part in parts {
            let draw = |&(clip, ref shapes): &(Rect, std::ops::Range<usize>)| {
                let scissor = place(clip.intersection(part)?);
                (!shapes.is_empty()).then(|| PassShapes { first: shapes.start, count: shapes.len(), scissor })
            };
            let draws = planned.iter().filter_map(draw).collect();
            planning.plan.passes.push(Pass { layer: None, area: place(part), turned, draws });
        }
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
    /// The scene's
    origin: (f32, f32),
    plan: Plan,
    /// For each shape, the float4 its data starts at
    data_starts: Vec<Option<usize>>,
    /// The scene's, by the address of the group's shape
    layers: HashMap<usize, PlannedLayer>,
}

impl Planning<'_> {
    /// Plans its layers, then its own shapes, and gives those.
    fn scene(&mut self, scene: &Scene) -> std::ops::Range<usize> {
        self.origin = scene.origin;
        self.layers.clear();
        self.layers(scene.shapes);
        self.shapes(scene.shapes)
    }

    /// Passes for the groups in `shapes`, innermost first.
    fn layers(&mut self, shapes: &[Shape]) {
        for shape in shapes {
            let Shape::Group { area, effect, shapes: inside } = shape else { continue };
            self.layers(inside);
            let Some(boxes) = layer_boxes(inside, *area, *effect, self.origin, self.plan.area) else { continue };
            let image = self.image(Image::Layer);
            self.layer_pass(inside, image, &boxes);
            let layer = PlannedLayer { image, source: boxes.source, group: boxes.group, effect: *effect };
            self.layers.insert(std::ptr::from_ref(shape) as usize, layer);
        }
    }

    fn layer_pass(&mut self, shapes: &[Shape], layer: usize, boxes: &LayerBoxes) {
        let [x, y, w, h] = boxes.used;
        let cleared = [x - LAYER_BORDER, y - LAYER_BORDER, w + 2 * LAYER_BORDER, h + 2 * LAYER_BORDER];
        // What's used is never empty or outside the picture
        let Some(area) = inside(cleared, self.plan.area) else { return };
        let mut draws = Vec::new();
        if let Some(scissor) = inside(boxes.drawn_in, self.plan.area) {
            let shapes = self.shapes(shapes);
            if !shapes.is_empty() {
                draws.push(PassShapes { first: shapes.start, count: shapes.len(), scissor });
            }
        }
        self.plan.passes.push(Pass { layer: Some(layer), area, turned: false, draws });
    }

    fn shapes(&mut self, shapes: &[Shape]) -> std::ops::Range<usize> {
        let first = self.plan.shapes.len();
        for shape in shapes {
            self.shape(shape);
        }
        first..self.plan.shapes.len()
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
            let key = bitmap_key(bitmap.key);
            let (index, at, size) = self.place(key, (bitmap.width, bitmap.height), &bitmap.pixels);
            draw.colour_at = corners(part_at(at, needs.part), size);
            image = index;
        }
        if let Some(ramp) = &needs.ramp {
            let (index, at, size) = self.place_rgba(key_of(Data::Ramp, ramp), (RAMP_SAMPLES as u32, 1), ramp);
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

    /// The image a bitmap is in, where it is there, and that image's size. ASTC always has its own.
    fn place(&mut self, key: u64, size: (u32, u32), pixels: &Pixels) -> (usize, [u32; 4], (u32, u32)) {
        match pixels {
            Pixels::Rgba(rgba) => self.place_rgba(key, size, rgba),
            Pixels::Astc4x4(blocks) => self.place_own(key, size, true, || Pixels::Astc4x4(blocks.clone())),
        }
    }

    /// The image colour data `key` is in, where it is there, and that image's size.
    fn place_rgba(&mut self, key: u64, size: (u32, u32), rgba: &[u8]) -> (usize, [u32; 4], (u32, u32)) {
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
                    self.plan.uploads.push(Upload { into, size, pixels: Pixels::Rgba(rgba) });
                    at
                }
            };
            return (0, at, self.planner.colours.size());
        }
        self.place_own(key, size, false, || Pixels::Rgba(rgba.to_vec()))
    }

    fn place_own(&mut self, key: u64, size: (u32, u32), astc: bool, pixels: impl FnOnce() -> Pixels) -> (usize, [u32; 4], (u32, u32)) {
        if self.planner.own.insert(key, self.planner.frame).is_none() {
            self.plan.uploads.push(Upload { into: Destination::Own { key }, size, pixels: pixels() });
        }
        let own = Image::Own { key, size, astc };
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

/// `drawn_in` cut to the target, as GL does with scissors but Murrine doesn't; `None` if none is left
fn inside([x, y, w, h]: [i32; 4], (width, height): (u32, u32)) -> Option<Rect> {
    let (left, top) = (x.max(0), y.max(0));
    let (right, bottom) = ((x + w).min(width as i32), (y + h).min(height as i32));
    (left < right && top < bottom).then(|| Rect { x: left as u32, y: top as u32, w: (right - left) as u32, h: (bottom - top) as u32 })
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
        Shape::Bitmap { bitmap: Arc::new(Bitmap { key, width, height, pixels: Pixels::Rgba(rgba) }), part: None, area, radius: 0.0, filter: Filter::Linear, clip: None, tint: None }
    }

    fn group(area: Area, clip: bool, shapes: Vec<Shape>) -> Shape {
        Shape::Group { area, effect: Effect { alpha: 0.5, rotate: 30.0, scale: 1.5, clip }, shapes }
    }

    fn plan(planner: &mut Planner, shapes: &[Shape]) -> Plan {
        let clip = Rect::of_size(AREA);
        planner.plan(&[Scene { shapes, origin: (0.0, 0.0), clip }], &[clip], AREA, false)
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
    fn forgotten_pictures_are_let_go_at_once() {
        let mut planner = Planner::with_colour_atlas((32, 32));
        let big = [bitmap(2, (64, 64))];
        let Destination::Own { key } = plan(&mut planner, &big).uploads[0].into else { panic!("it's in the atlas") };
        planner.forget(&[2, 3]);
        assert_eq!(plan(&mut planner, &[]).dropped, [key]);
        assert!(plan(&mut planner, &[]).dropped.is_empty());

        // Each fills the atlas, so the next only fits once the one before is gone.
        for key in 10..15 {
            let plan = plan(&mut planner, &[bitmap(key, (30, 30))]);
            assert_eq!((plan.images.len(), plan.uploads.len()), (1, 1));
            planner.forget(&[key]);
        }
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
            let [PassShapes { first, count, .. }] = pass.draws[..] else { panic!("it isn't one draw") };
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
        assert_eq!(plan.passes, [Pass { layer: None, area: Rect::of_size(AREA), turned: false, draws: Vec::new() }]);
    }

    fn rect(x: u32, y: u32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn each_part_draws_what_touches_it_in_order() {
        let shapes = [bitmap(1, (8, 8))];
        let scene = |clip: Rect| Scene { shapes: &shapes, origin: (clip.x as f32, clip.y as f32), clip };
        let scenes = [scene(rect(0, 0, 40, 40)), scene(rect(80, 80, 20, 20)), scene(rect(20, 20, 40, 40)), scene(rect(0, 90, 5, 5))];
        let parts = [rect(10, 10, 20, 20), rect(50, 50, 40, 40), rect(60, 0, 5, 5)];
        let plan = Planner::default().plan(&scenes, &parts, AREA, false);

        // The last scene touches no part, and the others are only prepared once.
        assert_eq!(plan.shapes.iter().map(|shape| shape.local[0] + 0.0).collect::<Vec<_>>(), [0.0, 80.0, 20.0]);
        let draw = |first, scissor| PassShapes { first, count: 1, scissor };
        let pass = |area, draws| Pass { layer: None, area, turned: false, draws };
        assert_eq!(
            plan.passes,
            [
                pass(parts[0], vec![draw(0, rect(10, 10, 20, 20)), draw(2, rect(20, 20, 10, 10))]),
                pass(parts[1], vec![draw(1, rect(80, 80, 10, 10)), draw(2, rect(50, 50, 10, 10))]),
                pass(parts[2], vec![]),
            ]
        );
    }

    #[test]
    fn a_turned_pictures_parts_and_scissors_are_turned() {
        let shapes = [bitmap(1, (8, 8))];
        let scene = Scene { shapes: &shapes, origin: (0.0, 0.0), clip: rect(0, 0, 10, 20) };
        let plan = Planner::default().plan(&[scene], &[rect(5, 0, 30, 40)], AREA, true);
        assert_eq!(plan.passes, [Pass { layer: None, area: rect(65, 60, 30, 40), turned: true, draws: vec![PassShapes { first: 0, count: 1, scissor: rect(90, 80, 5, 20) }] }]);
    }

    /// The same shapes can be in two scenes, so a layer is only for the scene it was planned for.
    #[test]
    fn scenes_dont_share_layers() {
        let shapes = [group(Area { x: 0.0, y: 0.0, w: 20.0, h: 20.0 }, true, vec![bitmap(1, (20, 20))])];
        let clip = Rect::of_size(AREA);
        let scenes = [(5.0, 5.0), (50.0, 60.0)].map(|origin| Scene { shapes: &shapes, origin, clip });
        let plan = Planner::default().plan(&scenes, &[clip, clip], AREA, false);
        assert_eq!(plan.passes.iter().map(|pass| pass.layer).collect::<Vec<_>>(), [Some(1), Some(2), None, None]);
        let images = |pass: &Pass| pass.draws.iter().map(|draw| plan.shapes[draw.first].image).collect::<Vec<_>>();
        assert_eq!(images(&plan.passes[2]), [1, 2]);
        assert_eq!(images(&plan.passes[3]), [1, 2]);
        assert_eq!(plan.passes[0].area, rect(2, 2, 26, 26));
    }

    #[test]
    fn scissors_are_cut_to_the_target() {
        assert_eq!(inside([-5, 10, 20, 200], AREA), Some(rect(0, 10, 15, 90)));
        assert_eq!(inside([100, 0, 10, 10], AREA), None);
        assert_eq!(inside([-10, 0, 10, 10], AREA), None);
        assert_eq!(inside([5, 5, 0, 5], AREA), None);
    }

    #[test]
    fn part_of_a_bitmap_reads_only_that_part_of_its_one_upload() {
        let Shape::Bitmap { bitmap, area, .. } = bitmap(3, (12, 6)) else { unreachable!() };
        let part = BitmapPart { x: 7, y: 1, w: 4, h: 4 };
        let drawn = |part| Shape::Bitmap { bitmap: Arc::clone(&bitmap), part, area, radius: 0.0, filter: Filter::Linear, clip: None, tint: None };
        let planned = plan(&mut Planner::with_colour_atlas((32, 32)), &[drawn(None), drawn(Some(part))]);
        assert_eq!(planned.uploads.len(), 1);
        let [whole, cell] = [0, 1].map(|n| planned.shapes[n].colour_at.map(|at| at * 32.0));
        assert_eq!(cell, [whole[0] + 7.0, whole[1] + 1.0, whole[0] + 11.0, whole[1] + 5.0]);
    }
}
