use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_widget::caps::{self, Cap, CapPixel, DrawnCap, Labels, over_premultiplied};

use crate::widgets::Change;

/// Pre-rendered key labels, stored sparsely so compositing touches only covered pixels.
pub struct Overlay {
    width: usize,
    height: usize,
    pixels: Vec<CapPixel>,
}

impl Overlay {
    /// Draws the labels at the keys' real positions, scaled from the panel to `width` x `height`.
    pub fn build(labels: &Labels, width: usize, height: usize) -> Self {
        Self { width, height, pixels: caps::label_plane(labels, width, height) }
    }

    /// Every key's cap with its label, each covering just that key, as the key layer's label layers start.
    #[cfg_attr(windows, allow(dead_code, reason = "only the keyboard has a label plane"))]
    pub fn all_key_labels(labels: &Labels, width: usize, height: usize) -> Vec<Change> {
        Self::caps(labels, &caps::base_caps(labels), width, height)
    }

    /// Each changed key's cap redrawn, covering just that key.
    pub fn caps(labels: &Labels, changes: &[(usize, Cap)], width: usize, height: usize) -> Vec<Change> {
        let label = |DrawnCap { x, y, w, h, pixels }| Change::Label { at: Rect { x, y, w, h }, pixels };
        caps::draw(labels, changes, width, height).into_iter().map(label).collect()
    }

    #[cfg(windows)]
    pub fn fits(&self, width: usize, height: usize) -> bool {
        (self.width, self.height) == (width, height)
    }

    #[cfg(windows)]
    pub fn composite_onto(&self, frame: &mut [u32]) {
        for p in &self.pixels {
            let dst = &mut frame[p.index as usize];
            *dst = blend(*dst, p.color, p.alpha);
        }
    }

    /// The labels as a premultiplied-alpha ARGB image, for a display plane that blends in hardware.
    #[cfg_attr(windows, allow(dead_code, reason = "only the keyboard has a label plane"))]
    pub fn premultiplied_argb(&self) -> Vec<u32> {
        let mut image = vec![0u32; self.width * self.height];
        for p in &self.pixels {
            let dst = &mut image[p.index as usize];
            *dst = over_premultiplied(*dst, p.color, p.alpha);
        }
        image
    }
}

#[cfg_attr(not(windows), allow(dead_code, reason = "only the preview window blends labels itself"))]
fn blend(dst: u32, src: u32, alpha: u8) -> u32 {
    let a = alpha as u32;
    let mix = |shift: u32| {
        let s = (src >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        ((s * a + d * (255 - a) + 127) / 255) << shift
    };
    mix(16) | mix(8) | mix(0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glassdeck_layout::keymap::Keymap;
    use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH, Variant};
    use glassdeck_widget::caps::Face;
    use resvg::tiny_skia::Pixmap;

    use super::*;

    #[test]
    fn opaque_blend_takes_source() {
        assert_eq!(blend(0x12_34_56, 0xAB_CD_EF, 255), 0xAB_CD_EF);
    }

    #[test]
    fn transparent_blend_keeps_destination() {
        assert_eq!(blend(0x12_34_56, 0xAB_CD_EF, 0), 0x12_34_56);
    }

    #[test]
    fn half_blend_mixes_each_channel() {
        assert_eq!(blend(0x00_00_00, 0xFE_FE_FE, 128), 0x7F_7F_7F);
    }

    /// Every way the keyboard draws keys, over grey: the starting plane of each layout, then placed keys one by one.
    fn all_looks() -> Pixmap {
        let (width, height) = (PANEL_WIDTH as usize, PANEL_HEIGHT as usize);
        let mut looks = Pixmap::new(PANEL_WIDTH as u32, 3 * PANEL_HEIGHT as u32).unwrap();
        looks.fill(resvg::tiny_skia::Color::from_rgba8(128, 128, 128, 255));
        let mut paste = |(left, top): (usize, usize), row: usize, pixels: &[u32]| {
            for (i, pixel) in pixels.iter().enumerate() {
                let at = ((top + i / row) * width + left + i % row) * 4;
                for (channel, shift) in [16, 8, 0].into_iter().enumerate() {
                    let below = u32::from(looks.data()[at + channel]);
                    looks.data_mut()[at + channel] = (((pixel >> shift) & 0xFF) + below * (255 - (pixel >> 24)) / 255) as u8;
                }
            }
        };
        for (n, variant) in [Variant::Ansi, Variant::Iso].into_iter().enumerate() {
            let labels = Labels { font: glassdeck_widget::built_in_font(), variant, keymap: Keymap::default_for(variant) };
            paste((0, n * height), width, &Overlay::build(&labels, width, height).premultiplied_argb());
        }
        let mut face = Pixmap::new(90, 60).unwrap();
        for (i, pixel) in face.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = [(i % 90) as u8, (i / 90) as u8, 40, 120];
        }
        let labels = Labels { font: glassdeck_widget::built_in_font(), variant: Variant::Ansi, keymap: Keymap::default_for(Variant::Ansi) };
        let placed = |face: &Face| Cap::Placed { name: "F8".into(), face: face.clone() };
        let picture = Face::Picture(Arc::new(face));
        let caps = [(0, placed(&Face::Empty)), (8, placed(&picture)), (29, placed(&picture)), (75, placed(&picture)), (40, Cap::Label("A long label that shrinks".into()))];
        for change in Overlay::caps(&labels, &caps, width, height) {
            let Change::Label { at, pixels } = change else { unreachable!("caps are labels") };
            paste((at.x as usize, 2 * height + at.y as usize), at.w as usize, &pixels);
        }
        looks
    }

    /// `testdata/keys.png` was drawn before the drawing moved to glassdeck-widget.
    #[test]
    fn keys_look_as_they_did_before_the_app_shared_their_drawing() {
        let before = Pixmap::decode_png(include_bytes!("../testdata/keys.png")).unwrap();
        let now = all_looks();
        assert_eq!((now.width(), now.height()), (before.width(), before.height()));
        let differing = now.data().iter().zip(before.data()).filter(|(now, before)| now.abs_diff(**before) > 1).count();
        assert_eq!(differing, 0, "colour values that differ by more than rounding");
    }
}
