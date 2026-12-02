//! The built-in key effect: each key lights up while it's held, and a ring spreads out from it. Every
//! press has its own layer on the effect layer's `Screen`, until its effect has finished.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use glassdeck_widget::{Area, Color, Paint, Shape};

use crate::widgets::rect::Rect;

/// How long a ring takes to spread out and fade
const RIPPLE: Duration = Duration::from_millis(450);
/// How long a key's light takes to fade once it's up
const LINGER: Duration = Duration::from_millis(300);
/// How far a ring spreads from the key's centre, in key widths
const REACH: f32 = 1.5;
const RING_WIDTH: f32 = 6.0;
/// The bottom line's blue, as in the receiver's `indicator`
const BLUE: Color = Color { r: 141, g: 188, b: 255, a: 255 };
const GLOW_ALPHA: f32 = 0.35;
const KEY_RADIUS: f32 = 10.0;
/// How long the layer stays on, wiped, after the last effect: turning it on again takes the display
/// several frames
pub const KEEP_ON: Duration = Duration::from_secs(5);

/// What the key effect layer shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Off,
    /// Nothing, since `since`, but it's on
    Wiped { since: Instant },
    Effects,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerEvent {
    /// A frame was handed over, with effects in it or wiped
    Drew { effects: bool, at: Instant },
    /// Nothing to draw at `now`
    Idle(Instant),
}

/// Whether the layer comes off the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerAction {
    Keep,
    TakeOff,
}

/// Every change to what the layer shows goes through here; the test walks the table.
pub fn layer_step(layer: Layer, event: LayerEvent) -> (Layer, LayerAction) {
    use LayerAction::{Keep, TakeOff};
    match (layer, event) {
        (_, LayerEvent::Drew { effects: true, .. }) => (Layer::Effects, Keep),
        (Layer::Effects | Layer::Off, LayerEvent::Drew { effects: false, at }) => (Layer::Wiped { since: at }, Keep),
        (Layer::Wiped { .. }, LayerEvent::Drew { effects: false, .. }) => (layer, Keep),
        (Layer::Wiped { since }, LayerEvent::Idle(now)) if now >= since + KEEP_ON => (Layer::Off, TakeOff),
        (_, LayerEvent::Idle(_)) => (layer, Keep),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Held,
    Released { at: Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Up(Instant),
    Tick(Instant),
}

/// Every change to a press goes through here. `None`: its effect has finished, so it's gone. The test
/// walks the table.
pub fn step(since: Instant, stage: Stage, event: Event) -> Option<Stage> {
    match (stage, event) {
        (Stage::Held, Event::Up(at)) => Some(Stage::Released { at }),
        (Stage::Held, Event::Tick(_)) | (Stage::Released { .. }, Event::Up(_)) => Some(stage),
        (Stage::Released { at }, Event::Tick(now)) if now >= since + RIPPLE && now >= at + LINGER => None,
        (Stage::Released { .. }, Event::Tick(_)) => Some(stage),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub key: u16,
    /// The key in upright panel pixels: x, y, width, height
    pub at: [u16; 4],
    pub since: Instant,
    pub stage: Stage,
}

/// The presses whose effect is still showing, by the layer each is on.
#[derive(Default)]
pub struct Presses {
    live: BTreeMap<u32, Press>,
    next: u32,
}

impl Presses {
    /// A key that's already held stays one press; one that's fading starts another over it.
    pub fn down(&mut self, key: u16, at: [u16; 4], now: Instant) {
        if self.live.values().any(|press| press.key == key && press.stage == Stage::Held) {
            return;
        }
        self.live.insert(self.next, Press { key, at, since: now, stage: Stage::Held });
        self.next = self.next.wrapping_add(1);
    }

    pub fn up(&mut self, key: u16, now: Instant) {
        for press in self.live.values_mut().filter(|press| press.key == key) {
            press.stage = step(press.since, press.stage, Event::Up(now)).unwrap_or(press.stage);
        }
    }

    /// Moves every press on to `now`, and gives the layers of those that finished.
    pub fn tick(&mut self, now: Instant) -> Vec<u32> {
        let mut finished = Vec::new();
        self.live.retain(|&layer, press| match step(press.since, press.stage, Event::Tick(now)) {
            Some(stage) => {
                press.stage = stage;
                true
            }
            None => {
                finished.push(layer);
                false
            }
        });
        finished
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Press)> {
        self.live.iter().map(|(&layer, press)| (layer, press))
    }
}

/// Where `press` draws on a `screen`-sized layer at `now`, and its shapes there, on a layer drawn at
/// `scale` times the panel's size. `None` if none of it is on the screen.
pub fn look(press: &Press, now: Instant, screen: (u32, u32), scale: f32) -> Option<(Rect, Vec<Shape>)> {
    let [x, y, w, h] = press.at.map(|side| f32::from(side) * scale);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let reach = w.max(h) * REACH;
    let left = (cx - reach).floor().clamp(0.0, screen.0 as f32);
    let top = (cy - reach).floor().clamp(0.0, screen.1 as f32);
    let right = (cx + reach).ceil().clamp(0.0, screen.0 as f32);
    let bottom = (cy + reach).ceil().clamp(0.0, screen.1 as f32);
    let area = Rect { x: left as u32, y: top as u32, w: (right - left) as u32, h: (bottom - top) as u32 };
    if area.pixels() == 0 {
        return None;
    }

    let mut shapes = Vec::new();
    let glow = match press.stage {
        Stage::Held => GLOW_ALPHA,
        Stage::Released { at } => GLOW_ALPHA * (1.0 - fraction(now.saturating_duration_since(at), LINGER)),
    };
    if glow > 0.0 {
        let fill = Paint::Solid(with_alpha(BLUE, glow));
        shapes.push(Shape::Rect { area: Area { x: x - left, y: y - top, w, h }, fill: Some(fill), stroke: None, radius: KEY_RADIUS * scale });
    }
    let spread = fraction(now.saturating_duration_since(press.since), RIPPLE);
    if spread < 1.0 {
        let fade = (1.0 - spread) * (1.0 - spread);
        let from = w.min(h) / 2.0;
        let width = RING_WIDTH * scale;
        let r = from + spread * (reach - width - from);
        shapes.push(Shape::Arc { cx: cx - left, cy: cy - top, r, from: 0.0, to: 360.0, width, color: with_alpha(BLUE, fade) });
    }
    Some((area, shapes))
}

fn fraction(elapsed: Duration, of: Duration) -> f32 {
    (elapsed.as_secs_f32() / of.as_secs_f32()).clamp(0.0, 1.0)
}

fn with_alpha(color: Color, alpha: f32) -> Color {
    Color { a: (f32::from(color.a) * alpha).round() as u8, ..color }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_whole_press_table() {
        let since = Instant::now();
        let at = |ms: u64| since + Duration::from_millis(ms);
        let released = Stage::Released { at: at(100) };
        for (stage, event, expected) in [
            (Stage::Held, Event::Up(at(100)), Some(released)),
            (Stage::Held, Event::Tick(at(5000)), Some(Stage::Held)),
            (released, Event::Up(at(200)), Some(released)),
            (released, Event::Tick(at(300)), Some(released)),
            (released, Event::Tick(at(449)), Some(released)),
            (released, Event::Tick(at(450)), None),
            (Stage::Released { at: at(1000) }, Event::Tick(at(1299)), Some(Stage::Released { at: at(1000) })),
            (Stage::Released { at: at(1000) }, Event::Tick(at(1300)), None),
        ] {
            assert_eq!(step(since, stage, event), expected, "{stage:?} on {event:?}");
        }
    }

    #[test]
    fn walks_the_whole_layer_table() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let wiped = Layer::Wiped { since: at(0) };
        let drew = |effects| LayerEvent::Drew { effects, at: at(0) };
        for (layer, event, expected) in [
            (Layer::Off, drew(true), (Layer::Effects, LayerAction::Keep)),
            (wiped, drew(true), (Layer::Effects, LayerAction::Keep)),
            (Layer::Effects, drew(true), (Layer::Effects, LayerAction::Keep)),
            (Layer::Effects, drew(false), (wiped, LayerAction::Keep)),
            (Layer::Off, drew(false), (wiped, LayerAction::Keep)),
            (wiped, LayerEvent::Drew { effects: false, at: at(10) }, (wiped, LayerAction::Keep)),
            (wiped, LayerEvent::Idle(at(4999)), (wiped, LayerAction::Keep)),
            (wiped, LayerEvent::Idle(at(5000)), (Layer::Off, LayerAction::TakeOff)),
            (Layer::Off, LayerEvent::Idle(at(9000)), (Layer::Off, LayerAction::Keep)),
            (Layer::Effects, LayerEvent::Idle(at(9000)), (Layer::Effects, LayerAction::Keep)),
        ] {
            assert_eq!(layer_step(layer, event), expected, "{layer:?} on {event:?}");
        }
    }

    #[test]
    fn a_held_key_is_one_press_and_a_fading_one_starts_another() {
        let now = Instant::now();
        let mut presses = Presses::default();
        presses.down(7, [0, 0, 10, 10], now);
        presses.down(7, [0, 0, 10, 10], now);
        assert_eq!(presses.iter().count(), 1);
        presses.up(7, now + Duration::from_millis(50));
        presses.down(7, [0, 0, 10, 10], now + Duration::from_millis(60));
        assert_eq!(presses.iter().count(), 2);
        presses.up(7, now + Duration::from_millis(70));
        assert_eq!(presses.tick(now + Duration::from_millis(500)), [0]);
        assert_eq!(presses.tick(now + Duration::from_millis(520)), [1]);
        assert!(presses.is_empty());
    }

    #[test]
    fn a_press_lights_its_key_and_its_ring_spreads_and_fades() {
        let since = Instant::now();
        let press = Press { key: 1, at: [100, 200, 100, 100], since, stage: Stage::Held };
        let (area, shapes) = look(&press, since, (1920, 1080), 1.0).unwrap();
        assert_eq!(area, Rect { x: 0, y: 100, w: 300, h: 300 });
        let [Shape::Rect { area: lit, .. }, Shape::Arc { cx, cy, r, color, .. }] = &shapes[..] else { panic!("{shapes:?}") };
        assert_eq!((lit.x, lit.y, lit.w, *cx, *cy, *r, color.a), (100.0, 100.0, 100.0, 150.0, 150.0, 50.0, 255));

        let later = look(&press, since + Duration::from_millis(225), (1920, 1080), 1.0).unwrap().1;
        let [_, Shape::Arc { r, color, .. }] = &later[..] else { panic!("{later:?}") };
        assert!(*r > 50.0 && color.a < 255 && color.a > 0, "{r} {}", color.a);
        assert_eq!(look(&press, since + RIPPLE, (1920, 1080), 1.0).unwrap().1.len(), 1, "the ring has gone, the light stays while held");

        let up = Press { stage: Stage::Released { at: since }, ..press };
        assert!(look(&up, since + RIPPLE, (1920, 1080), 1.0).unwrap().1.is_empty(), "both have faded");
    }

    #[test]
    fn a_half_size_layer_draws_everything_at_half_size() {
        let press = Press { key: 1, at: [100, 200, 100, 100], since: Instant::now(), stage: Stage::Held };
        let (area, shapes) = look(&press, press.since, (960, 540), 0.5).unwrap();
        assert_eq!(area, Rect { x: 0, y: 50, w: 150, h: 150 });
        let [Shape::Rect { area: lit, radius, .. }, Shape::Arc { r, width, .. }] = &shapes[..] else { panic!("{shapes:?}") };
        assert_eq!((lit.x, lit.y, lit.w, *radius, *r, *width), (50.0, 50.0, 50.0, KEY_RADIUS / 2.0, 25.0, RING_WIDTH / 2.0));
    }

    #[test]
    fn a_ring_near_the_edge_is_cut_to_the_screen() {
        let press = Press { key: 0, at: [0, 980, 100, 100], since: Instant::now(), stage: Stage::Held };
        let (area, _) = look(&press, press.since, (1920, 1080), 1.0).unwrap();
        assert_eq!(area, Rect { x: 0, y: 880, w: 200, h: 200 });
        assert!(look(&Press { at: [3000, 3000, 10, 10], ..press }, press.since, (1920, 1080), 1.0).is_none());
    }
}
