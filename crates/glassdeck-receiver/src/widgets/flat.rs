//! Widgets drawn as pixels, blended where they overlap, for when there's no GPU to do it.

use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use glassdeck_gpu::widgets::rect::Rect;

/// Premultiplied ARGB, row by row
pub struct Look {
    pub at: Rect,
    pub pixels: Vec<u32>,
}

#[derive(Default)]
pub struct Flat {
    /// By layer, so from the bottom one to the top
    looks: BTreeMap<u32, Look>,
}

impl Flat {
    /// Puts a widget's new look on `layer`, and gives where its old one was.
    pub fn put(&mut self, layer: u32, at: Rect, pixels: Vec<u32>) -> Result<Option<Rect>> {
        ensure!(pixels.len() as u64 == at.pixels(), "a widget at {at:?} has {} pixels", pixels.len());
        Ok(self.looks.insert(layer, Look { at, pixels }).map(|look| look.at))
    }

    /// Gives where the widget on `layer` was, if there was one.
    pub fn remove(&mut self, layer: u32) -> Option<Rect> {
        self.looks.remove(&layer).map(|look| look.at)
    }

    /// Every widget, from the bottom one to the top
    pub fn looks(&self) -> impl Iterator<Item = &Look> {
        self.looks.values()
    }

    /// Everything in `area`, over nothing
    #[cfg(any(target_os = "linux", test))]
    pub fn blended(&self, area: Rect) -> Vec<u32> {
        let mut blended = vec![0; area.pixels() as usize];
        for Look { at, pixels } in self.looks() {
            let Some(part) = at.intersection(area) else { continue };
            for y in part.y..part.y + part.h {
                for x in part.x..part.x + part.w {
                    let above = pixels[((y - at.y) * at.w + x - at.x) as usize];
                    let below = &mut blended[((y - area.y) * area.w + x - area.x) as usize];
                    *below = over(above, *below);
                }
            }
        }
        blended
    }
}

/// Premultiplied `above` over `below`
pub fn over(above: u32, below: u32) -> u32 {
    let uncovered = 255 - (above >> 24);
    let mix = |shift: u32| {
        let (a, b) = (above >> shift & 0xff, below >> shift & 0xff);
        (a + (b * uncovered + 127) / 255).min(255) << shift
    };
    mix(24) | mix(16) | mix(8) | mix(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u32 = 0xffff_0000;
    const HALF_BLUE: u32 = 0x8000_0080;

    fn rect(x: u32, y: u32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn widgets_blend_by_layer_whatever_order_they_arrive_in() {
        let mut flat = Flat::default();
        assert_eq!(flat.put(5, rect(1, 0, 2, 1), vec![HALF_BLUE; 2]).unwrap(), None);
        assert_eq!(flat.put(2, rect(0, 0, 2, 1), vec![RED; 2]).unwrap(), None);
        assert_eq!(flat.blended(rect(0, 0, 4, 1)), [RED, over(HALF_BLUE, RED), HALF_BLUE, 0]);
        assert_eq!(flat.blended(rect(1, 0, 1, 1)), [0xff7f_0080]);
    }

    #[test]
    fn whats_under_a_widget_comes_back_when_it_goes() {
        let mut flat = Flat::default();
        let at = rect(3, 4, 2, 2);
        flat.put(1, at, vec![RED; 4]).unwrap();
        flat.put(2, at, vec![HALF_BLUE; 4]).unwrap();
        assert_eq!(flat.remove(2), Some(at));
        assert_eq!(flat.remove(2), None);
        assert_eq!(flat.blended(at), [RED; 4]);
        assert_eq!(flat.put(1, rect(0, 0, 1, 1), vec![RED]).unwrap(), Some(at));
        assert_eq!(flat.blended(at), [0; 4]);
        assert!(flat.put(1, at, vec![RED]).is_err());
    }

    #[test]
    fn nothing_over_something_changes_nothing() {
        assert_eq!(over(0, HALF_BLUE), HALF_BLUE);
        assert_eq!(over(RED, HALF_BLUE), RED);
        assert_eq!(over(HALF_BLUE, 0), HALF_BLUE);
    }
}
