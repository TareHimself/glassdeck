//! Records what `Planner` plans as jobs for Murrine. Whoever has the painter submits them.

use std::collections::HashMap;

use anyhow::{Context, Result, ensure};
use murrine::framebuffer::{Area, Image};
use murrine::pass::{Draw, Pass, Recorder};
use murrine::pipeline::Blending;
use murrine::program::Program;
use murrine::texture::{self, AstcImage, Tables, TextureWords};
use glassdeck_widget::Pixels;
use murrine::{Frame, Kbase, Memory, Work};

use super::plan::{self, Destination, PassShapes, Plan, Planner, Scene, Upload};
use super::rect::Rect;
use crate::gpu_shape::{GpuShape, WidgetRoot};

const PAGE: usize = 4096;
const ROW_ALIGN: u32 = 64;
const SHAPE_WORDS: usize = size_of::<GpuShape>() / 4;
const ROOT_WORDS: usize = size_of::<WidgetRoot>() / 4;
const VERTICES: usize = 6;
/// More of a frame than a pass's descriptors take, or one of its draws'
const PASS_BYTES: usize = 4096;
/// As much of a frame as a texture's descriptors take, with their alignment
const TEXTURE_BYTES: usize = 128;
const TRANSPARENT: [u8; 4] = [0; 4];

/// An image, and the memory it's in
struct Texture<'a> {
    memory: Memory<'a>,
    image: Image,
    stride: u32,
}

impl<'a> Texture<'a> {
    fn new(gpu: &'a Kbase, (width, height): (u32, u32)) -> Result<Self> {
        let stride = (width * 4).next_multiple_of(ROW_ALIGN);
        let memory = gpu.alloc((stride as usize * height as usize).div_ceil(PAGE))?;
        let image = Image::rgba8(memory.gpu_address(0), width, height, stride)?;
        Ok(Self { memory, image, stride })
    }

    fn size(&self) -> (u32, u32) {
        (self.image.width(), self.image.height())
    }

    fn write(&mut self, (x, y): (u32, u32), upload: &Upload) -> Result<()> {
        let (width, height) = upload.size;
        let (across, down) = self.size();
        ensure!(x + width <= across && y + height <= down, "a {width}x{height} upload at ({x}, {y}) is outside its {across}x{down} image");
        let Pixels::Rgba(rgba) = &upload.pixels else { anyhow::bail!("an RGBA image can't take ASTC blocks") };
        let pixels: Vec<u32> = rgba.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        for (row, pixels) in (y..).zip(pixels.chunks(width as usize)) {
            self.memory.write_u32s(row as usize * self.stride as usize + x as usize * 4, pixels);
        }
        Ok(())
    }
}

/// An ASTC 4x4 picture, and the memory its blocks are in
struct AstcTexture<'a> {
    memory: Memory<'a>,
    image: AstcImage,
    stride: u32,
}

impl<'a> AstcTexture<'a> {
    fn new(gpu: &'a Kbase, (width, height): (u32, u32)) -> Result<Self> {
        let stride = AstcImage::stride_for(width);
        let memory = gpu.alloc((stride as usize * AstcImage::rows(height) as usize).div_ceil(PAGE))?;
        let image = AstcImage::new(memory.gpu_address(0), width, height, stride)?;
        Ok(Self { memory, image, stride })
    }

    fn write(&mut self, upload: &Upload) -> Result<()> {
        let Pixels::Astc4x4(blocks) = &upload.pixels else { anyhow::bail!("an ASTC image can't take RGBA") };
        let (width, height) = upload.size;
        let row = AstcImage::row_bytes(width) as usize;
        ensure!(blocks.len() == row * AstcImage::rows(height) as usize, "{} bytes aren't a {width}x{height} picture's ASTC 4x4 blocks", blocks.len());
        for (line, blocks) in blocks.chunks(row).enumerate() {
            let words: Vec<u32> = blocks.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
            self.memory.write_u32s(line * self.stride as usize, &words);
        }
        Ok(())
    }
}

/// A picture with an image of its own
enum Own<'a> {
    Rgba(Texture<'a>),
    Astc(AstcTexture<'a>),
}

pub(crate) fn area_of(image: &Image, Rect { x, y, w, h }: Rect) -> Result<Area> {
    ensure!(w > 0 && h > 0, "there's nothing in a {w}x{h} area");
    Area::new(image, [x, y], [x + w - 1, y + h - 1])
}

/// Where in an image the picture goes
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub image: Image,
    pub at: Rect,
}

/// Draws widget scenes with Murrine.
pub struct MurrinePainter<'a> {
    gpu: &'a Kbase,
    recorder: Recorder<'a>,
    planner: Planner,
    atlas: Texture<'a>,
    own: HashMap<u64, Own<'a>>,
    /// Groups' layers, reused from frame to frame in the order they're drawn
    layers: Vec<Texture<'a>>,
    shapes: Memory<'a>,
    shapes_bytes: usize,
    frame: Frame<'a>,
    frame_bytes: usize,
}

impl<'a> MurrinePainter<'a> {
    pub fn new(gpu: &'a Kbase) -> Result<Self> {
        let program = Program::parse(
            include_str!("../../../../native/glassdeck-shaderc/compiled/widgets.json"),
            include_bytes!("../../../../native/glassdeck-shaderc/compiled/widgets.vert.bin"),
            include_bytes!("../../../../native/glassdeck-shaderc/compiled/widgets.frag.bin"),
        )?;
        ensure!(program.info.root_bytes as usize == size_of::<WidgetRoot>(), "the widget shader's root isn't a WidgetRoot");
        let planner = Planner::default();
        Ok(Self {
            gpu,
            recorder: Recorder::new(gpu, program)?,
            atlas: Texture::new(gpu, planner.atlas_size())?,
            planner,
            own: HashMap::new(),
            layers: Vec::new(),
            shapes: gpu.alloc(1)?,
            shapes_bytes: PAGE,
            frame: Frame::new(gpu, 1)?,
            frame_bytes: PAGE,
        })
    }

    /// Lets go of bitmaps that won't be drawn again, by their own keys, at the next `record`.
    pub fn forget(&mut self, bitmaps: &[u64]) {
        self.planner.forget(bitmaps);
    }

    /// Records redrawing `parts` of the picture in `target`, as `Planner::plan` plans it, as jobs. They're atoms from
    /// `first_atom` on, and each needs the one before. There are none for no parts. After an error,
    /// make a new painter: this one may not have what its planner thinks it has.
    ///
    /// # Safety
    /// This writes memory that the jobs from its last call use, so they must all have finished. Until
    /// the new ones have too, this painter and the target image's memory must be kept and left alone.
    pub unsafe fn record(&mut self, scenes: &[Scene], parts: &[Rect], turned: bool, target: &Target, first_atom: u8) -> Result<Vec<Work>> {
        let area = (target.at.w, target.at.h);
        let plan = self.planner.plan(scenes, parts, area, turned);
        self.make_room(&plan)?;
        self.upload(&plan)?;
        self.write_shapes(&plan);

        let tables = self.tables(&plan)?;
        let mut work = Vec::new();
        for pass in &plan.passes {
            let Target { image, at } = match pass.layer {
                Some(index) => Target { image: self.image(&plan, index)?, at: Rect::of_size(plan.area) },
                None => *target,
            };
            let in_image = |rect: Rect| area_of(&image, Rect { x: at.x + rect.x, y: at.y + rect.y, ..rect });
            let roots: Vec<_> = pass.draws.iter().map(|&draw| self.root(&plan, pass, draw)).collect();
            let draw = |(shapes, root): (&PassShapes, _)| {
                Ok(Draw {
                    viewport: area_of(&image, at)?,
                    scissor: in_image(shapes.scissor)?,
                    blending: Blending::Premultiplied,
                    tables: Some(tables),
                    root,
                    vertices: u32::try_from(shapes.count * VERTICES)?,
                })
            };
            let draws: Vec<Draw> = pass.draws.iter().zip(roots.iter().map(|root| &root[..])).map(draw).collect::<Result<_>>()?;
            let area = in_image(pass.area)?;
            let recorded = self.recorder.record(&mut self.frame, &Pass { image, area, background: TRANSPARENT, draws: &draws })?;
            let atom = u8::try_from(work.len()).ok().and_then(|used| first_atom.checked_add(used));
            let atom = atom.filter(|&atom| atom < u8::MAX).context("the scene has too many passes for the atoms left")?;
            work.extend(recorded.work(atom));
        }
        Ok(work)
    }

    /// Makes what this plan needs, and lets go of what it doesn't.
    fn make_room(&mut self, plan: &Plan) -> Result<()> {
        for key in &plan.dropped {
            self.own.remove(key);
        }
        for image in &plan.images {
            if let plan::Image::Own { key, size, astc } = *image
                && !self.own.contains_key(&key)
            {
                let own = if astc { Own::Astc(AstcTexture::new(self.gpu, size)?) } else { Own::Rgba(Texture::new(self.gpu, size)?) };
                self.own.insert(key, own);
            }
        }
        self.layers.retain(|layer| layer.size() == plan.area);
        let layers = plan.images.iter().filter(|image| **image == plan::Image::Layer).count();
        while self.layers.len() < layers {
            self.layers.push(Texture::new(self.gpu, plan.area)?);
        }

        let shapes = size_of_val(&plan.shapes[..]) + size_of_val(&plan.data[..]);
        if shapes > self.shapes_bytes {
            let bytes = shapes.next_power_of_two();
            self.shapes = self.gpu.alloc(bytes / PAGE)?;
            self.shapes_bytes = bytes;
        }
        // A scene can be drawn in several parts, with vertices of its own in each
        let draws = plan.passes.iter().flat_map(|pass| &pass.draws);
        let drawn: usize = draws.clone().map(|draw| draw.count).sum();
        let vertices = drawn * VERTICES * self.recorder.vertex_bytes() as usize;
        let frame = PAGE + (plan.passes.len() + draws.count()) * PASS_BYTES + plan.images.len() * TEXTURE_BYTES + vertices;
        if frame > self.frame_bytes {
            let bytes = frame.next_power_of_two();
            self.frame = Frame::new(self.gpu, bytes / PAGE)?;
            self.frame_bytes = bytes;
        } else {
            // SAFETY: `record`'s caller says the last frame's jobs have finished.
            unsafe { self.frame.reset() };
        }
        Ok(())
    }

    fn upload(&mut self, plan: &Plan) -> Result<()> {
        for upload in &plan.uploads {
            match upload.into {
                Destination::Atlas { x, y } => self.atlas.write((x, y), upload)?,
                Destination::Own { key } => match self.own.get_mut(&key).context("an upload's image wasn't made")? {
                    Own::Rgba(texture) => texture.write((0, 0), upload)?,
                    Own::Astc(texture) => texture.write(upload)?,
                },
            }
        }
        Ok(())
    }

    fn write_shapes(&mut self, plan: &Plan) {
        let base = self.shapes.gpu_address(0);
        let shapes = plan.shapes.iter().flat_map(|shape| {
            let data = if shape.data == 0 { 0 } else { base + shape.data };
            // SAFETY: GpuShape is repr(C) with no padding of its own, so it's all initialised words.
            unsafe { std::mem::transmute::<GpuShape, [u32; SHAPE_WORDS]>(GpuShape { data, ..*shape }) }
        });
        let words: Vec<u32> = shapes.chain(plan.data.iter().map(|float| float.to_bits())).collect();
        self.shapes.write_u32s(0, &words);
    }

    fn root(&self, plan: &Plan, pass: &plan::Pass, draw: PassShapes) -> [u32; ROOT_WORDS] {
        let root = WidgetRoot {
            shapes: self.shapes.gpu_address(draw.first * size_of::<GpuShape>()),
            area: [plan.area.0 as f32, plan.area.1 as f32],
            turned: pass.turned.into(),
            padding: 0,
        };
        // SAFETY: WidgetRoot is repr(C) with no padding of its own, so it's all initialised words.
        unsafe { std::mem::transmute::<WidgetRoot, [u32; ROOT_WORDS]>(root) }
    }

    fn tables(&mut self, plan: &Plan) -> Result<Tables> {
        let mut textures: Vec<TextureWords> = Vec::new();
        for index in 0..plan.images.len() {
            if let plan::Image::Own { key, astc: true, .. } = plan.images[index] {
                let Some(Own::Astc(astc)) = self.own.get(&key) else { anyhow::bail!("an ASTC texture wasn't made") };
                let surface = self.frame.push(&texture::astc_surface(&astc.image)?)?;
                textures.push(texture::astc_texture(&astc.image, surface)?);
                continue;
            }
            let image = self.image(plan, index)?;
            let surface = self.frame.push(&texture::surface(&image)?)?;
            textures.push(texture::texture(&image, surface)?);
        }
        Ok(Tables {
            textures: self.frame.push_slice(textures.as_flattened())?,
            texture_count: u32::try_from(textures.len())?,
            samplers: self.frame.push_slice(&texture::linear_sampler()?)?,
            sampler_count: 1,
        })
    }

    /// Entry `index` of the plan's texture table
    fn image(&self, plan: &Plan, index: usize) -> Result<Image> {
        let texture = match *plan.images.get(index).context("a pass's layer isn't in the texture table")? {
            plan::Image::Atlas => &self.atlas,
            plan::Image::Own { key, .. } => match self.own.get(&key).context("a texture wasn't made")? {
                Own::Rgba(texture) => texture,
                Own::Astc(_) => anyhow::bail!("an ASTC picture is only sampled"),
            },
            plan::Image::Layer => {
                let before = plan.images[..index].iter().filter(|image| **image == plan::Image::Layer).count();
                self.layers.get(before).context("a layer wasn't made")?
            }
        };
        Ok(texture.image)
    }
}
