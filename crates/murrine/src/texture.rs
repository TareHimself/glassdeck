//! Texture and sampler descriptors, filled in as Mesa's `pan_sampled_texture_emit` and PanVK do for 2D
//! images with one level.

use anyhow::{Result, bail, ensure};

use crate::framebuffer::{Image, ImageFormat};
use crate::program::{Program, TableUse};
use crate::ptr::GpuPtr;
use crate::v7::{
    Channel, Format, PixelFormat, RgbComponentOrder, Sampler, SurfaceWithStride, Texture,
    TextureDimension, TextureLayout,
};

pub type Surface = [u32; SurfaceWithStride::SIZE / 4];
pub type TextureWords = [u32; Texture::SIZE / 4];
pub type SamplerWords = [u32; Sampler::SIZE / 4];

/// The tables a draw's shaders pick textures and samplers from. A shader can also pick an entry that's
/// only known as it runs, and nothing checks that against the count.
#[derive(Clone, Copy, Debug)]
pub struct Tables {
    /// `TextureWords`, one after another
    pub textures: GpuPtr<[u32]>,
    pub texture_count: u32,
    /// `SamplerWords`, one after another
    pub samplers: GpuPtr<[u32]>,
    pub sampler_count: u32,
}

impl Tables {
    pub(crate) fn check(tables: Option<&Self>, program: &Program) -> Result<()> {
        let (textures, samplers) =
            tables.map_or((0, 0), |tables| (tables.texture_count, tables.sampler_count));
        let fragment = &program.info.fragment;
        for (name, used, has) in
            [("textures", &fragment.textures, textures), ("samplers", &fragment.samplers, samplers)]
        {
            let TableUse { count, .. } = *used;
            ensure!(count <= has, "a program needs {count} {name}, but its table has {has}");
        }
        Ok(())
    }
}

/// Where a texture's pixels are, for `texture` to point at.
pub fn surface(image: &Image) -> Result<Surface> {
    let (pointer, stride) = image.linear()?;
    let surface = SurfaceWithStride {
        pointer,
        row_stride: i32::try_from(stride)?,
        surface_stride: 0,
    };
    Ok(surface.pack()?)
}

/// `surface` must be `image`'s own.
pub fn texture(image: &Image, surface: GpuPtr<Surface>) -> Result<TextureWords> {
    let format = match image.format() {
        ImageFormat::Rgba8 => Format::Rgba8Unorm,
        ImageFormat::Rgba16F => Format::Rgba16F,
        ImageFormat::Bgra8 => bail!("shaders can't read BGRA images"),
    };
    let format = PixelFormat { format, order: RgbComponentOrder::Rgba, srgb: false };
    let channels = [Channel::R, Channel::G, Channel::B, Channel::A];
    let texture = Texture {
        dimension: TextureDimension::_2D,
        width: image.width(),
        height: image.height(),
        surfaces: surface.address(),
        ..Texture::new(format, channels, TextureLayout::Linear)
    };
    Ok(texture.pack()?)
}

/// An ASTC 4x4 LDR picture's blocks: rows of 16-byte blocks, `stride` bytes apart. Shaders sample it
/// as RGBA; nothing can draw into it.
#[derive(Clone, Copy, Debug)]
pub struct AstcImage {
    base: u64,
    width: u32,
    height: u32,
    stride: u32,
}

impl AstcImage {
    /// The address's low bits say the block size, and 4x4's are 0, so it only needs the row alignment.
    const ALIGN: u32 = 64;

    pub fn new(base: u64, width: u32, height: u32, stride: u32) -> Result<Self> {
        let sides = 1..=1 << 16;
        ensure!(sides.contains(&width) && sides.contains(&height), "an image can't be {width}x{height}");
        ensure!(base.is_multiple_of(Self::ALIGN.into()), "ASTC blocks at {base:#x} aren't {}-byte aligned", Self::ALIGN);
        ensure!(stride.is_multiple_of(Self::ALIGN), "a stride of {stride} isn't a multiple of {}", Self::ALIGN);
        ensure!(stride >= Self::row_bytes(width), "a stride of {stride} is too short for {width} pixels of blocks");
        Ok(Self { base, width, height, stride })
    }

    /// A row of blocks without padding
    pub fn row_bytes(width: u32) -> u32 {
        width.div_ceil(4) * 16
    }

    /// The shortest stride a row of blocks can have
    pub fn stride_for(width: u32) -> u32 {
        Self::row_bytes(width).next_multiple_of(Self::ALIGN)
    }

    pub fn rows(height: u32) -> u32 {
        height.div_ceil(4)
    }
}

pub fn astc_surface(image: &AstcImage) -> Result<Surface> {
    Ok(SurfaceWithStride { pointer: image.base, row_stride: i32::try_from(image.stride)?, surface_stride: 0 }.pack()?)
}

/// `surface` must be `image`'s own.
pub fn astc_texture(image: &AstcImage, surface: GpuPtr<Surface>) -> Result<TextureWords> {
    let format = PixelFormat { format: Format::Astc2DLdr, order: RgbComponentOrder::Rgba, srgb: false };
    let texture = Texture {
        dimension: TextureDimension::_2D,
        width: image.width,
        height: image.height,
        surfaces: surface.address(),
        ..Texture::new(format, [Channel::R, Channel::G, Channel::B, Channel::A], TextureLayout::Linear)
    };
    Ok(texture.pack()?)
}

/// Blends neighbouring pixels, and repeats the edge ones outside the image.
pub fn linear_sampler() -> Result<SamplerWords> {
    Ok(Sampler { clamp_integer_array_indices: false, ..Sampler::default() }.pack()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linear_rgba8_texture_packs() {
        let image = Image::rgba8(0x7_0010_0000, 40, 30, 192).unwrap();
        assert_eq!(surface(&image).unwrap(), [0x10_0000, 7, 192, 0]);

        let words = texture(&image, GpuPtr::new(0x7_0000_0040)).unwrap();
        let (texture, two_d, rgba8) = (2, 2 << 4, (187 << 12) << 10);
        let (rgba, linear) = (0o3210, 2 << 12);
        assert_eq!(
            words,
            [texture | two_d | rgba8, 29 << 16 | 39, rgba | linear, 0, 0x40, 7, 0, 0]
        );
    }

    #[test]
    fn an_rgba16f_texture_only_differs_in_its_format() {
        let words = |format| {
            let image = Image::new(format, 0x1000, 24, 30, 192).unwrap();
            texture(&image, GpuPtr::new(0x40)).unwrap()
        };
        let (rgba8, rgba16f) = (words(ImageFormat::Rgba8), words(ImageFormat::Rgba16F));
        assert_eq!(rgba8[1..], rgba16f[1..]);
        assert_eq!((rgba8[0] >> 22, rgba16f[0] >> 22), (187, 223));
    }

    #[test]
    fn bgra_images_cant_be_textures() {
        let image = Image::new(ImageFormat::Bgra8, 0x1000, 40, 30, 192).unwrap();
        assert!(texture(&image, GpuPtr::new(0x40)).is_err());
    }

    #[test]
    fn an_astc_texture_only_differs_in_its_format() {
        let rgba8 = texture(&Image::rgba8(0x1000, 24, 30, 128).unwrap(), GpuPtr::new(0x40)).unwrap();
        let image = AstcImage::new(0x1000, 24, 30, AstcImage::stride_for(24)).unwrap();
        let astc = astc_texture(&image, GpuPtr::new(0x40)).unwrap();
        assert_eq!(rgba8[1..], astc[1..]);
        assert_eq!(astc[0] >> 22, Format::Astc2DLdr as u32);
        assert_eq!(astc_surface(&image).unwrap(), [0x1000, 0, 128, 0]);
        assert!(AstcImage::new(0x1010, 24, 30, 128).is_err(), "not 64-byte aligned");
        assert!(AstcImage::new(0x1000, 32, 30, 128).is_ok() && AstcImage::new(0x1000, 33, 30, 128).is_err(), "8 blocks of 16 bytes fit in 128");
    }

    #[test]
    fn a_linear_sampler_clamps_to_the_edge() {
        let words = linear_sampler().unwrap();
        let clamp = 9 << 8 | 9 << 12 | 9 << 16;
        let (round_to_even, seamless, normalized) = (1 << 21, 1 << 23, 1 << 25);
        assert_eq!(words, [1 | clamp | round_to_even | seamless | normalized, 0, 0, 0, 0, 0, 0, 0]);
    }
}
