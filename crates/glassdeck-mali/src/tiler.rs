//! The tiler's context and heap, filled in as Mesa does. The tiler writes to both, so each pass needs
//! new ones, though the heap's memory can be reused once a pass has finished.

use anyhow::{Result, ensure};

use crate::framebuffer::{Image, TILE};
use crate::ptr::GpuPtr;
use crate::v7::{TilerContext, TilerHeap};

pub type Heap = [u32; TilerHeap::SIZE / 4];
pub type Context = [u32; TilerContext::SIZE / 4];

/// A heap descriptor for `bytes` of GPU memory at `base`, on a GPU with `va_bits`-bit addresses. Its
/// end must be an address too, or the GPU faults, so it can't reach the top of GPU memory.
pub fn heap(base: u64, bytes: u32, va_bits: u8) -> Result<Heap> {
    let top = base + u64::from(bytes);
    ensure!(
        top < 1 << va_bits,
        "a tiler heap can't end at {top:#x}, which isn't a {va_bits}-bit address"
    );
    Ok(TilerHeap { size: bytes, base, bottom: base, top }.pack()?)
}

/// A context for drawing to `image`, on a GPU whose tiler can use `max_levels` levels at once.
pub fn context(image: &Image, heap: GpuPtr<Heap>, max_levels: u32) -> Result<Context> {
    let context = TilerContext {
        hierarchy_mask: hierarchy_mask(image.width(), image.height(), max_levels)?,
        fb_width: image.width(),
        fb_height: image.height(),
        heap: heap.address(),
        ..TilerContext::default()
    };
    Ok(context.pack()?)
}

/// Which bin sizes to use, a bit each from 16x16 up, as Mesa's `pan_select_tiler_hierarchy_mask`
/// picks them. The biggest must cover the whole image.
fn hierarchy_mask(width: u32, height: u32, max_levels: u32) -> Result<u32> {
    const BITS: u32 = 8;
    const SPREAD: [u32; BITS as usize] = [0, 0x80, 0x82, 0xa2, 0xaa, 0xea, 0xee, 0xfe];
    ensure!(max_levels > 0, "the tiler has no levels");
    let mask = SPREAD.get(max_levels as usize).copied().unwrap_or(0xff);
    let needed = u32::BITS - width.max(height).div_ceil(TILE).leading_zeros();
    Ok(mask << needed.saturating_sub(BITS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mask_fits_our_gpus_two_levels_and_covers_the_image() {
        assert_eq!(hierarchy_mask(200, 120, 2).unwrap(), 0x82);
        assert_eq!(hierarchy_mask(1920, 1080, 2).unwrap(), 0x82);
        assert_eq!(hierarchy_mask(8192, 16, 2).unwrap(), 0x82 << 2);
        assert!(hierarchy_mask(16, 16, 0).is_err());
    }

    #[test]
    fn a_context_and_heap_pack() {
        let image = Image::rgba8(0x1000, 200, 120, 1024).unwrap();
        let words = context(&image, GpuPtr::new(0x7_0000_0040), 2).unwrap();
        assert_eq!(words[..8], [0, 0, 0x82, 119 << 16 | 199, 0, 0, 0x40, 7]);
        assert!(words[8..].iter().all(|&word| word == 0));

        let words = heap(0x7_0010_0000, 0x10_0000, 35).unwrap();
        assert_eq!(words, [0, 0x10_0000, 0x10_0000, 7, 0x10_0000, 7, 0x20_0000, 7]);
    }

    #[test]
    fn a_heap_that_reaches_the_top_of_gpu_memory_is_refused() {
        assert!(heap(0x7_fff0_0000, 0x10_0000, 35).is_err());
        assert!(heap(0x7_fff0_0000, 0xf_f000, 35).is_ok());
    }
}
