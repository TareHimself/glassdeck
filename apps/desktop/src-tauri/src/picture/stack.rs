//! Lays pictures on each other, the first at the bottom.

use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use glassdeck_mcp::Area;
use image::imageops::{FilterType, crop_imm, resize};
use image::{ImageFormat, RgbImage, RgbaImage};

use super::Encoded;
use crate::images::PANEL;

/// The app's own background color
const DARK: [u8; 3] = [0x0d, 0x0f, 0x13];
const JPEG_QUALITY: u8 = 90;

/// A see-through picture, in premultiplied RGBA, with its top left corner's place.
pub struct Layer {
    pub x: u32,
    pub y: u32,
    pub picture: RgbaImage,
}

impl Layer {
    pub fn from_argb(x: u32, y: u32, (w, h): (u32, u32), pixels: &[u32]) -> Self {
        let rgba = pixels.iter().flat_map(|pixel| pixel.rotate_left(8).to_be_bytes()).collect();
        Self { x, y, picture: RgbaImage::from_raw(w, h, rgba).expect("one pixel for each place") }
    }
}

/// The picture so far, which nothing shows through.
pub struct Sheet(RgbImage);

impl Sheet {
    pub fn dark(w: u32, h: u32) -> Self {
        Self(RgbImage::from_pixel(w, h, image::Rgb(DARK)))
    }

    /// Dark, as big as the key area.
    pub fn panel() -> Self {
        Self::dark(PANEL.0, PANEL.1)
    }

    /// `picture`, made as big as the key area.
    pub fn filled_with(picture: RgbImage) -> Self {
        Self(if picture.dimensions() == PANEL { picture } else { resize(&picture, PANEL.0, PANEL.1, FilterType::Triangle) })
    }

    pub fn lay(&mut self, layer: &Layer) {
        for (x, y, over) in layer.picture.enumerate_pixels() {
            let Some(under) = self.0.get_pixel_mut_checked(layer.x + x, layer.y + y) else { continue };
            let kept = 255 - u32::from(over.0[3]);
            for (under, over) in under.0.iter_mut().zip(over.0) {
                *under = (u32::from(over) + (u32::from(*under) * kept + 127) / 255).min(255) as u8;
            }
        }
    }

    pub fn lay_all(&mut self, layers: &[Layer]) {
        layers.iter().for_each(|layer| self.lay(layer));
    }

    /// Only `area`, which is inside it.
    pub fn cut(&self, Area { x, y, w, h }: Area) -> Self {
        Self(crop_imm(&self.0, x, y, w, h).to_image())
    }

    pub fn png(&self) -> Result<Encoded> {
        let mut bytes = Vec::new();
        self.0.write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png).context("encoding the picture")?;
        Ok(Encoded { mime_type: "image/png", bytes, size: self.0.dimensions() })
    }

    pub fn jpeg(&self) -> Result<Encoded> {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY).encode_image(&self.0).context("encoding the picture")?;
        Ok(Encoded { mime_type: "image/jpeg", bytes, size: self.0.dimensions() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_covers_only_as_much_as_it_is_opaque() {
        let mut sheet = Sheet(RgbImage::from_pixel(4, 1, image::Rgb([100, 100, 100])));
        sheet.lay(&Layer::from_argb(1, 0, (4, 1), &[0xFF_01_02_03, 0x80_40_00_00, 0, 0xFF_FF_FF_FF]));
        let pixels: Vec<[u8; 3]> = sheet.0.pixels().map(|pixel| pixel.0).collect();
        assert_eq!(pixels, [[100, 100, 100], [1, 2, 3], [114, 50, 50], [100, 100, 100]]);
    }
}
