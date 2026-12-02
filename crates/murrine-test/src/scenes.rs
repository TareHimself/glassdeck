//! Reads the widget scenes in `crates/glassdeck-gpu/testdata/widgets`, whose README has their format.
//! It refuses any that would have the shader read outside its memory, since nothing checks that later.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// From `GpuShape`, in words
pub const SHAPE_WORDS: usize = 40;
const KIND: usize = 10;
const PAINT_KIND: usize = 11;
const A: usize = 12;
const DATA: usize = 36;
const IMAGE: usize = 38;

const GRAPH: u32 = 2;
const PATH: u32 = 4;
const LAST_KIND: u32 = 6;
const LAST_PAINT_KIND: u32 = 2;

const TEXEL_BYTES: u64 = 16;
const MAX_SIDE: u32 = 4096;
const MAX_COUNT: f32 = 65536.0;

pub struct SceneFile {
    pub name: &'static str,
    pub json: &'static str,
    pub bin: &'static [u8],
    /// The largest difference allowed in any channel: what moving each pixel's place by 1/256 of a
    /// pixel or texel changes on a PC's GPU, plus 1
    pub tolerance: u8,
}

macro_rules! scene {
    ($name:literal, $tolerance:literal) => {
        SceneFile {
            name: $name,
            json: include_str!(concat!("../../glassdeck-gpu/testdata/widgets/", $name, ".json")),
            bin: include_bytes!(concat!("../../glassdeck-gpu/testdata/widgets/", $name, ".bin")),
            tolerance: $tolerance,
        }
    };
}

pub const SCENES: [SceneFile; 9] = [
    scene!("commands", 4),
    scene!("paths", 6),
    scene!("gradients", 3),
    scene!("shadows", 3),
    scene!("groups", 4),
    scene!("overlaps", 4),
    scene!("images", 5),
    scene!("sprites", 5),
    scene!("turned", 4),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Info {
    area: [u32; 2],
    buffer_bytes: usize,
    images: Vec<ImageInfo>,
    passes: Vec<Pass>,
    reference_offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageInfo {
    offset: Option<usize>,
    size: [u32; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    /// The layer it draws into, or the final picture
    pub target: Option<usize>,
    pub first_shape: usize,
    pub shapes: usize,
    pub turned: bool,
    /// x, y, width and height
    pub scissor: [u32; 4],
}

#[derive(Debug)]
pub enum Image {
    Uploaded { size: [u32; 2], pixels: Vec<u32> },
    /// As big as the scene
    Layer,
}

#[derive(Debug)]
pub struct Scene {
    pub area: [u32; 2],
    pub images: Vec<Image>,
    /// The last one draws the final picture. Each layer is drawn once, before it's used.
    pub passes: Vec<Pass>,
    pub reference: Vec<u32>,
    buffer: Vec<u32>,
}

impl Scene {
    pub fn parse(json: &str, bin: &[u8]) -> Result<Self> {
        let Info { area, buffer_bytes, images, passes, reference_offset } =
            serde_json::from_str(json)?;
        let images = images
            .into_iter()
            .map(|image| match image.offset {
                Some(offset) => {
                    let pixels = words(bin, offset, pixel_count(image.size)?)?;
                    Ok(Image::Uploaded { size: image.size, pixels })
                }
                None => {
                    ensure!(image.size == area, "a layer is {:?}, not {area:?}", image.size);
                    Ok(Image::Layer)
                }
            })
            .collect::<Result<_>>()?;
        ensure!(buffer_bytes.is_multiple_of(4), "the buffer isn't whole words");
        let scene = Self {
            area,
            images,
            passes,
            reference: words(bin, reference_offset, pixel_count(area)?)?,
            buffer: words(bin, 0, buffer_bytes / 4)?,
        };
        scene.check()?;
        Ok(scene)
    }

    pub fn buffer_bytes(&self) -> usize {
        size_of_val(&self.buffer[..])
    }

    /// The shapes and their data, for GPU address `base`
    pub fn buffer_at(&self, base: u64) -> Vec<u32> {
        let mut buffer = self.buffer.clone();
        for shape in buffer[..self.shape_count() * SHAPE_WORDS].as_chunks_mut::<SHAPE_WORDS>().0 {
            let data = data_of(shape);
            if data != 0 {
                let address = base + data;
                shape[DATA] = address as u32;
                shape[DATA + 1] = (address >> 32) as u32;
            }
        }
        buffer
    }

    fn shape_count(&self) -> usize {
        self.passes.iter().map(|pass| pass.first_shape + pass.shapes).max().unwrap_or(0)
    }

    fn check(&self) -> Result<()> {
        let (last, layers) = self.passes.split_last().context("there are no passes")?;
        ensure!(last.target.is_none(), "the last pass doesn't draw the final picture");
        ensure!(layers.iter().all(|pass| pass.target.is_some()), "two passes draw the final picture");

        let mut ready: Vec<bool> =
            self.images.iter().map(|image| matches!(image, Image::Uploaded { .. })).collect();
        ensure!(ready.first() == Some(&true), "image 0 isn't an uploaded one");

        let shapes_end = self
            .passes
            .iter()
            .try_fold(0, |end: usize, pass| {
                Some(end.max(pass.first_shape.checked_add(pass.shapes)?))
            })
            .and_then(|count| count.checked_mul(SHAPE_WORDS))
            .filter(|&end| end <= self.buffer.len())
            .context("a pass's shapes are outside the buffer")?;

        for (i, pass) in self.passes.iter().enumerate() {
            ensure!(pass.shapes > 0, "pass {i} has no shapes");
            let [x, y, width, height] = pass.scissor;
            let fits = |at: u32, side: u32, all: u32| {
                side > 0 && at.checked_add(side).is_some_and(|end| end <= all)
            };
            ensure!(
                fits(x, width, self.area[0]) && fits(y, height, self.area[1]),
                "pass {i}'s scissor {:?} isn't inside the scene",
                pass.scissor
            );
            let start = pass.first_shape * SHAPE_WORDS;
            let shapes = &self.buffer[start..start + pass.shapes * SHAPE_WORDS];
            for (n, shape) in shapes.as_chunks::<SHAPE_WORDS>().0.iter().enumerate() {
                self.check_shape(shape, shapes_end, &ready)
                    .with_context(|| format!("pass {i}, shape {n}"))?;
            }
            if let Some(target) = pass.target {
                let layer = matches!(self.images.get(target), Some(Image::Layer));
                ensure!(layer, "pass {i} draws into image {target}, which isn't a layer");
                ensure!(!ready[target], "pass {i} draws into layer {target} again");
                ready[target] = true;
            }
        }
        Ok(())
    }

    fn check_shape(
        &self,
        shape: &[u32; SHAPE_WORDS],
        shapes_end: usize,
        ready: &[bool],
    ) -> Result<()> {
        let (kind, paint_kind) = (shape[KIND], shape[PAINT_KIND]);
        ensure!(kind <= LAST_KIND, "there's no kind {kind}");
        ensure!(paint_kind <= LAST_PAINT_KIND, "there's no paint kind {paint_kind}");
        let mut floats = shape[..KIND].iter().chain(&shape[A..DATA]);
        ensure!(floats.all(|&word| f32::from_bits(word).is_finite()), "a float isn't finite");
        let image = shape[IMAGE];
        ensure!(ready.get(image as usize) == Some(&true), "image {image} isn't ready to sample");

        let texels = match kind {
            GRAPH => count(shape[A + 2])?,
            PATH => 2 * count(shape[A + 1])?,
            _ => 0,
        };
        let data = data_of(shape);
        if texels == 0 {
            ensure!(data == 0, "it has data, but reads none");
            return Ok(());
        }
        let inside = data
            .checked_add(texels * TEXEL_BYTES)
            .is_some_and(|end| end <= self.buffer_bytes() as u64);
        ensure!(
            data.is_multiple_of(TEXEL_BYTES) && data >= (shapes_end * 4) as u64 && inside,
            "its {texels} float4s at {data} aren't in the buffer's data"
        );
        Ok(())
    }
}

fn data_of(shape: &[u32; SHAPE_WORDS]) -> u64 {
    u64::from(shape[DATA + 1]) << 32 | u64::from(shape[DATA])
}

fn count(word: u32) -> Result<u64> {
    let count = f32::from_bits(word);
    ensure!(count.fract() == 0.0 && (0.0..=MAX_COUNT).contains(&count), "{count} isn't a count");
    Ok(count as u64)
}

fn pixel_count([width, height]: [u32; 2]) -> Result<usize> {
    let sides = 1..=MAX_SIDE;
    ensure!(sides.contains(&width) && sides.contains(&height), "a picture can't be {width}x{height}");
    Ok((width * height) as usize)
}

fn words(bin: &[u8], offset: usize, count: usize) -> Result<Vec<u32>> {
    let bytes = count
        .checked_mul(4)
        .and_then(|bytes| bin.get(offset..offset.checked_add(bytes)?))
        .with_context(|| format!("{count} words at {offset} aren't in the file"))?;
    Ok(bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(name: &str) -> &'static SceneFile {
        SCENES.iter().find(|scene| scene.name == name).unwrap()
    }

    /// `name`'s scene with one word of its first shape of `kind` changed
    fn changed(name: &str, kind: u32, word: usize, value: u32) -> Result<Scene> {
        let file = scene(name);
        let parsed = Scene::parse(file.json, file.bin).unwrap();
        let shapes = parsed.buffer.as_chunks::<SHAPE_WORDS>().0;
        let shape = shapes.iter().position(|shape| shape[KIND] == kind).unwrap();
        let at = (shape * SHAPE_WORDS + word) * 4;
        let mut bin = file.bin.to_vec();
        bin[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Scene::parse(file.json, &bin)
    }

    #[test]
    fn every_scene_is_accepted() {
        for file in &SCENES {
            Scene::parse(file.json, file.bin).unwrap_or_else(|e| panic!("{}: {e:#}", file.name));
        }
    }

    #[test]
    fn shapes_that_would_read_elsewhere_are_refused() {
        let huge = 60000.0f32.to_bits();
        for (name, kind, word, value) in [
            ("commands", GRAPH, A + 2, huge),
            ("commands", GRAPH, A + 2, f32::NAN.to_bits()),
            ("commands", GRAPH, DATA, 0),
            ("commands", GRAPH, DATA, 8),
            ("commands", GRAPH, DATA + 1, 1),
            ("paths", PATH, A + 1, huge),
            ("paths", PATH, A + 1, 1.5f32.to_bits()),
            ("paths", PATH, DATA, u32::MAX - 15),
            ("paths", PATH, KIND, LAST_KIND + 1),
            ("paths", PATH, IMAGE, 1),
            ("paths", PATH, 0, f32::INFINITY.to_bits()),
        ] {
            let result = changed(name, kind, word, value);
            assert!(result.is_err(), "{name}: kind {kind}, word {word} as {value:#x}");
        }
    }

    #[test]
    fn layers_must_be_drawn_once_and_before_theyre_sampled() {
        let file = scene("turned");
        assert!(Scene::parse(file.json, file.bin).is_ok());
        let compact: String = file.json.split_whitespace().collect();
        for (from, to) in [
            ("\"target\":1", "\"target\":0"),
            ("\"target\":1", "\"target\":9"),
            ("\"target\":1", "\"target\":null"),
            ("\"target\":null", "\"target\":1"),
            ("\"scissor\":[80,", "\"scissor\":[150,"),
            ("\"first_shape\":3", "\"first_shape\":3000000"),
        ] {
            let json = compact.replacen(from, to, 1);
            assert_ne!(json, compact, "{from} isn't in the JSON");
            assert!(Scene::parse(&json, file.bin).is_err(), "{from} as {to}");
        }
    }

    #[test]
    fn only_shapes_with_data_are_moved() {
        let file = scene("paths");
        let scene = Scene::parse(file.json, file.bin).unwrap();
        let base = 0x7_0000_0000;
        let moved = scene.buffer_at(base);
        let shapes = scene.shape_count() * SHAPE_WORDS;
        assert_eq!(moved[shapes..], scene.buffer[shapes..]);
        for (before, after) in scene.buffer[..shapes]
            .as_chunks::<SHAPE_WORDS>()
            .0
            .iter()
            .zip(moved[..shapes].as_chunks::<SHAPE_WORDS>().0)
        {
            let data = data_of(before);
            assert_eq!(data_of(after), if data == 0 { 0 } else { base + data });
        }
    }
}
