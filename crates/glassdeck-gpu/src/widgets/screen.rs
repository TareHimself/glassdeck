//! The widgets on screen, and what each display buffer lacks, so only that is drawn again.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use glassdeck_widget::Shape;

use super::plan::Scene;
use super::rect::Rect;

const BUFFERS: usize = 2;

struct Widget {
    at: Rect,
    shapes: Vec<Shape>,
}

pub struct Screen {
    size: (u32, u32),
    /// By layer, so from the bottom one to the top. They can overlap.
    widgets: BTreeMap<u32, Widget>,
    stale: [Vec<Rect>; BUFFERS],
}

impl Screen {
    /// Both buffers start out stale, as what's in them isn't known.
    pub fn new(size: (u32, u32)) -> Self {
        Self { size, widgets: BTreeMap::new(), stale: std::array::from_fn(|_| vec![Rect::of_size(size)]) }
    }

    /// Puts a widget's new look on `layer`, in place of what was there.
    pub fn put(&mut self, layer: u32, at: Rect, shapes: Vec<Shape>) -> Result<()> {
        ensure!(at.pixels() > 0 && Rect::of_size(self.size).contains(at), "a widget at {at:?} doesn't fit the {:?} screen", self.size);
        let before = self.widgets.insert(layer, Widget { at, shapes });
        self.spoil(before.map(|widget| widget.at).into_iter().chain([at]));
        Ok(())
    }

    pub fn remove(&mut self, layer: u32) {
        let before = self.widgets.remove(&layer);
        self.spoil(before.map(|widget| widget.at));
    }

    /// For when what's in the buffers isn't known any more, such as after drawing failed.
    pub fn spoil_all(&mut self) {
        self.spoil([Rect::of_size(self.size)]);
    }

    /// What buffer `index` lacks, which is drawn into it next. If that fails, call `spoil_all`.
    pub fn take_stale(&mut self, index: usize) -> Result<Vec<Rect>> {
        self.stale.get_mut(index).map(std::mem::take).with_context(|| format!("there's no display buffer {index}"))
    }

    /// Every widget, from the bottom one to the top
    pub fn scenes(&self) -> Vec<Scene<'_>> {
        self.widgets.values().map(|Widget { at, shapes }| Scene { shapes, origin: (at.x as f32, at.y as f32), clip: *at }).collect()
    }

    fn spoil(&mut self, changed: impl IntoIterator<Item = Rect>) {
        for rect in changed {
            for stale in &mut self.stale {
                add(stale, rect);
            }
        }
    }
}

/// Adds `rect` to `stale`, merged with those it can be without redrawing more pixels.
fn add(stale: &mut Vec<Rect>, mut rect: Rect) {
    while let Some(other) = stale.iter().position(|&other| rect.union(other).pixels() <= rect.pixels() + other.pixels()) {
        rect = rect.union(stale.swap_remove(other));
    }
    stale.push(rect);
}

#[cfg(test)]
mod tests {
    use glassdeck_widget::{Area, Color};

    use super::*;

    const SIZE: (u32, u32) = (64, 48);

    fn rect(x: u32, y: u32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    /// A widget whose only shape says which look it is
    fn look(id: u32) -> Vec<Shape> {
        let [r, g, b, a] = id.to_le_bytes();
        vec![Shape::Rect { area: Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, fill: Some(Color { r, g, b, a }.into()), stroke: None, radius: 0.0 }]
    }

    fn id_of(shapes: &[Shape]) -> u32 {
        let [Shape::Rect { fill: Some(glassdeck_widget::Paint::Solid(Color { r, g, b, a })), .. }] = shapes else { panic!("it isn't a look") };
        u32::from_le_bytes([*r, *g, *b, *a])
    }

    /// Replaces `rects` as our driver does. A pixel depends on everything below it, and on the order.
    fn draw(screen: &Screen, rects: &[Rect], picture: &mut [u32]) {
        for rect in rects {
            let mut fill = |area: Rect, colour: &dyn Fn(u32) -> u32| {
                for y in area.y..area.y + area.h {
                    for x in area.x..area.x + area.w {
                        let pixel = &mut picture[(y * SIZE.0 + x) as usize];
                        *pixel = colour(*pixel);
                    }
                }
            };
            fill(*rect, &|_| 0);
            for scene in screen.scenes() {
                if let Some(area) = scene.clip.intersection(*rect) {
                    let id = id_of(scene.shapes);
                    fill(area, &|below| below.wrapping_mul(31).wrapping_add(id));
                }
            }
        }
    }

    /// Small steps of a linear congruential generator, so every run makes the same changes
    struct Random(u32);

    impl Random {
        fn below(&mut self, limit: u32) -> u32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 16) % limit
        }
    }

    #[test]
    fn both_buffers_match_a_full_redraw_whatever_changes() {
        let pixels = (SIZE.0 * SIZE.1) as usize;
        let mut overlaps = 0;
        for seed in 0..50 {
            let mut random = Random(seed);
            let mut screen = Screen::new(SIZE);
            let mut buffers = [vec![0xdead_beef; pixels], vec![0x1234_5678; pixels]];
            let mut drawn = [0u64; BUFFERS];
            for step in 1..200 {
                for _ in 0..random.below(4) {
                    let layer = random.below(6);
                    if random.below(5) == 0 {
                        screen.remove(layer);
                        continue;
                    }
                    // Often only its look changes, as when a clock ticks.
                    let kept = screen.widgets.get(&layer).map(|widget| widget.at).filter(|_| random.below(2) == 0);
                    let (w, h) = (1 + random.below(30), 1 + random.below(30));
                    let at = kept.unwrap_or_else(|| rect(random.below(SIZE.0 - w + 1), random.below(SIZE.1 - h + 1), w, h));
                    screen.put(layer, at, look(step)).unwrap();
                }
                let scenes = screen.scenes();
                overlaps += scenes.iter().enumerate().flat_map(|(i, a)| scenes[i + 1..].iter().map(move |b| (a, b))).filter(|(a, b)| a.clip.intersection(b.clip).is_some()).count();

                // Not always the other buffer, so one can miss several changes
                let index = random.below(2) as usize;
                let stale = screen.take_stale(index).unwrap();
                drawn[index] += stale.iter().map(|rect| rect.pixels()).sum::<u64>();
                draw(&screen, &stale, &mut buffers[index]);
                let mut full = vec![0; pixels];
                draw(&screen, &[Rect::of_size(SIZE)], &mut full);
                assert!(buffers[index] == full, "seed {seed}, step {step}: buffer {index} differs");
            }
            assert!(drawn.iter().sum::<u64>() < 199 * pixels as u64, "it redrew everything");
        }
        assert!(overlaps > 1000, "only {overlaps} overlaps were tested");
    }

    #[test]
    fn only_whats_changed_is_stale() {
        let mut screen = Screen::new(SIZE);
        for index in 0..BUFFERS {
            assert_eq!(screen.take_stale(index).unwrap(), [Rect::of_size(SIZE)]);
            assert!(screen.take_stale(index).unwrap().is_empty());
        }
        let at = rect(0, 0, 10, 10);
        screen.put(1, at, look(1)).unwrap();
        screen.put(1, at, look(2)).unwrap();
        assert_eq!(screen.take_stale(0).unwrap(), [at]);

        let moved = rect(40, 30, 10, 10);
        screen.put(1, moved, look(3)).unwrap();
        assert_eq!(screen.take_stale(0).unwrap(), [at, moved]);
        assert_eq!(screen.take_stale(1).unwrap(), [at, moved]);
        screen.remove(1);
        screen.remove(1);
        assert_eq!(screen.take_stale(1).unwrap(), [moved]);
        assert!(screen.take_stale(BUFFERS).is_err());
    }

    #[test]
    fn rects_merge_only_when_that_redraws_no_more() {
        let merged = |rects: &[Rect]| {
            let mut stale = Vec::new();
            rects.iter().for_each(|&rect| add(&mut stale, rect));
            stale
        };
        let a = rect(0, 0, 10, 10);
        assert_eq!(merged(&[a, rect(2, 2, 3, 3)]), [a]);
        assert_eq!(merged(&[rect(2, 2, 3, 3), a]), [a]);
        assert_eq!(merged(&[a, rect(10, 0, 5, 10)]), [rect(0, 0, 15, 10)]);
        assert_eq!(merged(&[a, rect(9, 9, 10, 10)]).len(), 2);
        assert_eq!(merged(&[a, rect(20, 0, 10, 10), rect(10, 0, 10, 10)]), [rect(0, 0, 30, 10)]);
    }

    #[test]
    fn widgets_outside_the_screen_are_refused() {
        let mut screen = Screen::new(SIZE);
        for at in [rect(60, 0, 5, 5), rect(0, 47, 5, 2), rect(5, 5, 0, 5)] {
            assert!(screen.put(0, at, look(0)).is_err(), "{at:?}");
        }
    }

    #[test]
    fn higher_layers_come_later_whatever_order_they_arrive_in() {
        let mut screen = Screen::new(SIZE);
        for layer in [7, 2, 5] {
            screen.put(layer, rect(0, 0, 9, 9), look(layer)).unwrap();
        }
        screen.put(2, rect(1, 1, 9, 9), look(2)).unwrap();
        assert_eq!(screen.scenes().iter().map(|scene| id_of(scene.shapes)).collect::<Vec<_>>(), [2, 5, 7]);
    }
}
