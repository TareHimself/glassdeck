use std::path::Path;
use std::thread;

use anyhow::{Context, Result, bail, ensure};

use crate::image::{AstcImage, BLOCK_BYTES, Block};

type Encode = unsafe extern "C" fn(*const u8, u32, u32, u32, u32, f32, u32, *mut u8, usize) -> i32;

/// Mirrors `GdAstcStatus` in the wrapper's header.
const OK: i32 = 0;
const INVALID_ARGUMENT: i32 = 1;

/// astcenc's search effort, as its presets
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Fast,
    Medium,
    Thorough,
}

impl Quality {
    fn effort(self) -> f32 {
        match self {
            Self::Fast => 10.0,
            Self::Medium => 60.0,
            Self::Thorough => 98.0,
        }
    }
}

/// The instruction set an astcenc core was built for. With invariance on, both encode the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Isa {
    Sse41,
    /// With POPCNT, F16C and FMA, which the build may also use
    Avx2,
}

impl Isa {
    /// The fastest this CPU runs.
    pub fn fastest() -> Result<Self> {
        #[cfg(target_arch = "x86_64")]
        {
            let avx2 = std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("popcnt")
                && std::arch::is_x86_feature_detected!("f16c")
                && std::arch::is_x86_feature_detected!("fma");
            if avx2 {
                return Ok(Self::Avx2);
            }
            if std::arch::is_x86_feature_detected!("sse4.1") {
                return Ok(Self::Sse41);
            }
        }
        bail!("encoding ASTC needs an x86-64 CPU with SSE4.1")
    }

    fn library(self) -> &'static str {
        match self {
            Self::Sse41 => "glassdeck_astc_sse41",
            Self::Avx2 => "glassdeck_astc_avx2",
        }
    }
}

pub struct Encoder {
    encode: Encode,
    isa: Isa,
    _library: libloading::Library,
}

impl Encoder {
    /// Loads the fastest `glassdeck_astc` this CPU runs from `dir`.
    pub fn load(dir: &Path) -> Result<Self> {
        Self::load_for(dir, Isa::fastest()?)
    }

    pub fn load_for(dir: &Path, isa: Isa) -> Result<Self> {
        let path = dir.join(libloading::library_filename(isa.library()));
        // SAFETY: loading the wrapper runs no initialisers beyond the C++ runtime's.
        let library = unsafe { libloading::Library::new(&path) }.with_context(|| format!("loading {}", path.display()))?;
        // SAFETY: the symbol is the wrapper's export, declared with this signature in its header.
        let encode = unsafe { *library.get::<Encode>(b"gd_astc_encode\0")? };
        Ok(Self { encode, isa, _library: library })
    }

    pub fn isa(&self) -> Isa {
        self.isa
    }

    /// Encodes `rgba`, `width` x `height` pixels row by row with no padding, using every core.
    pub fn encode(&self, rgba: &[u8], width: u32, height: u32, block: Block, quality: Quality) -> Result<AstcImage> {
        ensure!(rgba.len() == width as usize * height as usize * 4, "{} bytes aren't {width}x{height} RGBA pixels", rgba.len());
        let (across, down) = block.count(width, height);
        let mut blocks = vec![0; across as usize * down as usize * BLOCK_BYTES];
        let threads = thread::available_parallelism().map_or(1, |n| n.get() as u32);
        // SAFETY: `rgba` holds the pixels the call reads, and `blocks` is exactly the size it writes.
        let status = unsafe {
            (self.encode)(rgba.as_ptr(), width, height, block.width(), block.height(), quality.effort(), threads, blocks.as_mut_ptr(), blocks.len())
        };
        match status {
            OK => AstcImage::new(block, width, height, blocks),
            INVALID_ARGUMENT => bail!("astcenc rejected a {width}x{height} picture"),
            other => bail!("astcenc failed with status {other}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn native() -> std::path::PathBuf {
        std::env::var_os("GLASSDECK_NATIVE").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/native"), Into::into)
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_flat_colour_encodes_to_one_block_each() {
        let encoder = Encoder::load(&native()).unwrap();
        let rgba: Vec<u8> = [40u8, 80, 120, 255].repeat(10 * 7);
        let image = encoder.encode(&rgba, 10, 7, Block::FOUR, Quality::Medium).unwrap();
        assert_eq!(image.size(), (10, 7));
        assert_eq!(image.blocks().len(), 3 * 2 * 16);
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn both_cores_encode_the_same_bytes() {
        let (width, height) = (61, 37);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                let a = ((x * 7 + y * 3) % 256) as u8;
                [((x * 4) as u8).min(a), ((y * 6) as u8).min(a), ((x ^ y) as u8).min(a), a]
            })
            .collect();
        let [sse, avx] = [Isa::Sse41, Isa::Avx2].map(|isa| {
            let encoder = Encoder::load_for(&native(), isa).unwrap();
            encoder.encode(&rgba, width, height, Block::FOUR, Quality::Medium).unwrap()
        });
        assert_eq!(sse, avx);
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn pixels_of_the_wrong_size_are_refused_before_astcenc() {
        let encoder = Encoder::load(&native()).unwrap();
        assert!(encoder.encode(&[0; 12], 2, 2, Block::FOUR, Quality::Fast).is_err());
    }
}
