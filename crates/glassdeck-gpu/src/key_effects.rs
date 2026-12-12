//! Key effects: the presses they draw, and the two kinds there are. The built-in one lights each key
//! while it's held and spreads a ring out from it; a scripted one runs a `keyboard.luau` that draws
//! each press with the widget `ui` API. Every press has its own layer on the effect layer's `Screen`,
//! until its effect has finished.

use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use fontdue::Font;
use glassdeck_draw::gl::PressValues;
use glassdeck_layout::{KEY_RADIUS, Variant};
use glassdeck_luau::{PackageResources, Print};
use glassdeck_package::{Board, EffectArea};
use glassdeck_proto::compositor::PanelRect;
use glassdeck_widget::{Area, Color, Drawn, EffectScript, Paint, PressView, Shape};

use crate::widgets::rect::Rect;
use crate::widgets::screen::Screen;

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
    /// The effect has nothing more to draw for it
    Done,
}

/// How long a press lasts once its key is up: until it's `at_least` old and has `linger`ed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lifetime {
    pub at_least: Duration,
    pub linger: Duration,
}

/// The built-in effect's: a quick tap's ring still spreads all the way out.
pub const BUILT_IN_LIFETIME: Lifetime = Lifetime { at_least: RIPPLE, linger: LINGER };

/// Every change to a press goes through here. `None`: its effect has finished, so it's gone. The test
/// walks the table.
pub fn step(since: Instant, stage: Stage, event: Event, lifetime: Lifetime) -> Option<Stage> {
    match (stage, event) {
        (_, Event::Done) => None,
        (Stage::Held, Event::Up(at)) => Some(Stage::Released { at }),
        (Stage::Held, Event::Tick(_)) | (Stage::Released { .. }, Event::Up(_)) => Some(stage),
        (Stage::Released { at }, Event::Tick(now)) if now >= since + lifetime.at_least && now >= at + lifetime.linger => None,
        (Stage::Released { .. }, Event::Tick(_)) => Some(stage),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub key: u16,
    pub at: PanelRect,
    pub since: Instant,
    pub stage: Stage,
}

/// The presses whose effect is still showing, by the layer each is on.
pub struct Presses {
    live: BTreeMap<u32, Press>,
    next: u32,
    lifetime: Lifetime,
}

impl Presses {
    pub fn new(lifetime: Lifetime) -> Self {
        Self { live: BTreeMap::new(), next: 0, lifetime }
    }

    /// A key that's already held stays one press; one that's fading starts another over it.
    pub fn down(&mut self, key: u16, at: PanelRect, now: Instant) {
        if self.live.values().any(|press| press.key == key && press.stage == Stage::Held) {
            return;
        }
        self.live.insert(self.next, Press { key, at, since: now, stage: Stage::Held });
        self.next = self.next.wrapping_add(1);
    }

    pub fn up(&mut self, key: u16, now: Instant) {
        for press in self.live.values_mut().filter(|press| press.key == key) {
            press.stage = step(press.since, press.stage, Event::Up(now), self.lifetime).unwrap_or(press.stage);
        }
    }

    /// Moves every press on to `now`, and gives the layers of those that finished.
    pub fn tick(&mut self, now: Instant) -> Vec<u32> {
        let mut finished = Vec::new();
        let lifetime = self.lifetime;
        self.live.retain(|&layer, press| match step(press.since, press.stage, Event::Tick(now), lifetime) {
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

    /// The effect has finished `layer`'s press before its time.
    pub fn finish(&mut self, layer: u32) {
        let Some(press) = self.live.get(&layer) else { return };
        if step(press.since, press.stage, Event::Done, self.lifetime).is_none() {
            self.live.remove(&layer);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Press)> {
        self.live.iter().map(|(&layer, press)| (layer, press))
    }
}

/// The key of `press` on a layer drawn at `scale` times the panel's size.
fn key_on_layer(press: &Press, scale: f32) -> Area {
    let [x, y, w, h] = press.at.sides().map(|side| f32::from(side) * scale);
    Area { x, y, w, h }
}

/// The box from `left`, `top` to `right`, `bottom`, cut to a `screen`-sized layer, with where `key` is
/// in it. `None` if none of it is on the screen.
fn cut_to_screen(screen: (u32, u32), [left, top, right, bottom]: [f32; 4], key: Area) -> Option<(Rect, Area)> {
    let left = left.floor().clamp(0.0, screen.0 as f32);
    let top = top.floor().clamp(0.0, screen.1 as f32);
    let right = right.ceil().clamp(0.0, screen.0 as f32);
    let bottom = bottom.ceil().clamp(0.0, screen.1 as f32);
    let area = Rect { x: left as u32, y: top as u32, w: (right - left) as u32, h: (bottom - top) as u32 };
    (area.pixels() > 0).then_some((area, Area { x: key.x - left, y: key.y - top, ..key }))
}

/// The room around its key a press may draw in, in key heights, so a wide key's area stays around it
pub const AROUND_KEY: f32 = 2.0;

/// The effect layer's size as a share of the panel's: effects draw in its pixels
pub const EFFECT_SCALE: f32 = 0.5;

/// The box a scripted effect draws `press` in, on a `screen`-sized layer drawn at `scale` times the
/// panel's size, with where the key is in it. `None` if none of it is on the screen.
pub fn drawing_area(area: EffectArea, press: &Press, screen: (u32, u32), scale: f32) -> Option<(Rect, Area)> {
    let key = key_on_layer(press, scale);
    let margin = key.h * AROUND_KEY;
    let bounds = match area {
        EffectArea::Key => [key.x - margin, key.y - margin, key.x + key.w + margin, key.y + key.h + margin],
        EffectArea::Board => [0.0, 0.0, screen.0 as f32, screen.1 as f32],
    };
    cut_to_screen(screen, bounds, key)
}

/// Where `press` draws on a `screen`-sized layer at `now`, and its shapes there, on a layer drawn at
/// `scale` times the panel's size. `None` if none of it is on the screen.
pub fn look(press: &Press, now: Instant, screen: (u32, u32), scale: f32) -> Option<(Rect, Vec<Shape>)> {
    let on_layer = key_on_layer(press, scale);
    let (cx, cy) = (on_layer.x + on_layer.w / 2.0, on_layer.y + on_layer.h / 2.0);
    let reach = on_layer.w.max(on_layer.h) * REACH;
    let (area, key) = cut_to_screen(screen, [cx - reach, cy - reach, cx + reach, cy + reach], on_layer)?;
    let mut shapes = Vec::new();
    let glow = match press.stage {
        Stage::Held => GLOW_ALPHA,
        Stage::Released { at } => GLOW_ALPHA * (1.0 - fraction(now.saturating_duration_since(at), LINGER)),
    };
    if glow > 0.0 {
        let fill = Paint::Solid(with_alpha(BLUE, glow));
        shapes.push(Shape::Rect { area: key, fill: Some(fill), stroke: None, radius: KEY_RADIUS * scale });
    }
    let spread = fraction(now.saturating_duration_since(press.since), RIPPLE);
    if spread < 1.0 {
        let fade = (1.0 - spread) * (1.0 - spread);
        let from = key.w.min(key.h) / 2.0;
        let width = RING_WIDTH * scale;
        let r = from + spread * (reach - width - from);
        let (cx, cy) = (key.x + key.w / 2.0, key.y + key.h / 2.0);
        shapes.push(Shape::Arc { cx, cy, r, from: 0.0, to: 360.0, width, color: with_alpha(BLUE, fade) });
    }
    Some((area, shapes))
}

/// How `press` looks to a script effect at `now`, in panel pixels. It draws in `at` on a layer drawn at
/// `scale` times the panel's size, with its key at `key_area` in it.
pub fn press_view(press: &Press, at: Rect, key_area: Area, now: Instant, scale: f32) -> PressView {
    let released = match press.stage {
        Stage::Held => None,
        Stage::Released { at } => Some(now.saturating_duration_since(at).as_secs_f32()),
    };
    let panel = |Area { x, y, w, h }: Area| Area { x: x / scale, y: y / scale, w: w / scale, h: h / scale };
    let area = panel(Area { x: at.x as f32, y: at.y as f32, w: at.w as f32, h: at.h as f32 });
    PressView { key: press.key, key_area: panel(key_area), area, age: now.saturating_duration_since(press.since).as_secs_f32(), released }
}

/// `press` at `now` as a shader effect's `Press` has it: in panel pixels, `released` negative while held.
pub fn press_values(press: &Press, now: Instant) -> PressValues {
    let [x, y, w, h] = press.at.sides().map(f32::from);
    let released = match press.stage {
        Stage::Held => -1.0,
        Stage::Released { at } => now.saturating_duration_since(at).as_secs_f32(),
    };
    PressValues {
        key_index: u32::from(press.key),
        key_center: [x + w / 2.0, y + h / 2.0],
        key_size: [w, h],
        age: now.saturating_duration_since(press.since).as_secs_f32(),
        released,
    }
}

/// How long a shader effect's press lasts: until `linger` after release. A shader can't end one sooner.
pub fn shader_lifetime(linger: f32) -> Lifetime {
    Lifetime { at_least: Duration::ZERO, linger: Duration::from_secs_f32(linger) }
}

/// What a press draws in a frame.
pub struct PressLook {
    /// Where on the layer
    pub at: Rect,
    pub shapes: Vec<Shape>,
    /// The effect has nothing more to draw for it
    pub done: bool,
}

/// Which effect draws the presses.
#[expect(clippy::large_enum_variant, reason = "there's one, for the life of the process")]
pub enum KeyEffect {
    BuiltIn,
    Scripted { script: EffectScript, area: EffectArea, linger: Duration, font: &'static Font },
}

impl KeyEffect {
    /// Options from the effect's host half, for its script. The ring has no host half.
    pub fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        match self {
            Self::BuiltIn => bail!("the built-in key effect has no options"),
            Self::Scripted { script, .. } => script.deliver_options(payload),
        }
    }

    /// A message from the effect's host half, for its script.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        match self {
            Self::BuiltIn => bail!("the built-in key effect has no host half"),
            Self::Scripted { script, .. } => script.deliver_message(message, payload),
        }
    }

    /// Key `key`, from 0 in the layout's order, went down or came up, for its script. The ring has none.
    pub fn deliver_key(&self, key: u16, down: bool) -> Result<()> {
        match self {
            Self::BuiltIn => Ok(()),
            Self::Scripted { script, .. } => script.deliver_key(key, down),
        }
    }

    pub fn run_due_timers(&self, now: Instant) -> Result<()> {
        match self {
            Self::BuiltIn => Ok(()),
            Self::Scripted { script, .. } => script.run_due_timers(now),
        }
    }

    pub fn next_timer(&self) -> Option<Instant> {
        match self {
            Self::BuiltIn => None,
            Self::Scripted { script, .. } => script.next_timer(),
        }
    }

    /// A script effect from its `.board`, which says where it draws and how long a press lingers.
    /// `layout` places `script.keys`. `print` takes what the script prints, instead of the process's own
    /// output. `font` draws its text.
    pub fn scripted(board: &Path, layout: Variant, print: Option<Print>, font: &'static Font) -> Result<Self> {
        let board = Rc::new(Board::open(board)?);
        let details = *board.manifest().effect().with_context(|| format!("{} isn't a key effect", board.id()))?;
        let source = board.keyboard_script()?.with_context(|| format!("{} has no keyboard.luau", board.id()))?;
        let messages = board.bridge_script()?;
        let script = EffectScript::start(&source, messages.as_deref(), PackageResources::of(&board), layout, print)
            .with_context(|| format!("starting the key effect {}", board.id()))?;
        Ok(Self::Scripted { script, area: details.area, linger: Duration::from_secs_f32(details.linger), font })
    }

    pub fn lifetime(&self) -> Lifetime {
        match self {
            Self::BuiltIn => BUILT_IN_LIFETIME,
            Self::Scripted { linger, .. } => Lifetime { at_least: Duration::ZERO, linger: *linger },
        }
    }

    /// What `press` draws at `now` on a `screen`-sized layer drawn at `scale` times the panel's size.
    /// `None` if none of it is on the screen.
    pub fn draw(&mut self, press: &Press, now: Instant, screen: (u32, u32), scale: f32) -> Result<Option<PressLook>> {
        match self {
            Self::BuiltIn => Ok(look(press, now, screen, scale).map(|(at, shapes)| PressLook { at, shapes, done: false })),
            Self::Scripted { script, area, font, .. } => {
                let Some((at, key_area)) = drawing_area(*area, press, screen, scale) else { return Ok(None) };
                let view = press_view(press, at, key_area, now, scale);
                let drawn = script.draw_press(&view, (view.area.w.round() as u32, view.area.h.round() as u32), font)?;
                let shapes = drawn.shapes.into_iter().map(|shape| shape.scaled(scale)).collect();
                Ok(Some(PressLook { at, shapes, done: drawn.done }))
            }
        }
    }
}

/// Puts what `effect` draws at `now` for each live press on its layer of `screen`, an effect layer
/// `size` big at `scale` times the panel's; presses whose effect has finished leave both.
pub fn draw_presses(effect: &mut KeyEffect, presses: &mut Presses, screen: &mut Screen, now: Instant, size: (u32, u32), scale: f32) -> Result<()> {
    let mut finished = Vec::new();
    for (layer, press) in presses.iter() {
        match effect.draw(press, now, size, scale)? {
            Some(PressLook { done: true, .. }) => finished.push(layer),
            Some(PressLook { at, shapes, done: false }) => screen.put(layer, at, Drawn::Scene(shapes))?,
            None => screen.remove(layer),
        }
    }
    for layer in finished {
        presses.finish(layer);
        screen.remove(layer);
    }
    Ok(())
}

fn fraction(elapsed: Duration, of: Duration) -> f32 {
    (elapsed.as_secs_f32() / of.as_secs_f32()).clamp(0.0, 1.0)
}

fn with_alpha(color: Color, alpha: f32) -> Color {
    Color { a: (f32::from(color.a) * alpha).round() as u8, ..color }
}

#[cfg(test)]
mod tests {
    use glassdeck_widget::built_in_font;

    use super::*;

    fn rect(x: u16, y: u16, width: u16, height: u16) -> PanelRect {
        PanelRect { x, y, width, height }
    }

    #[test]
    fn a_shader_gets_its_press_in_panel_pixels_and_released_only_once_up() {
        let since = Instant::now();
        let held = Press { key: 52, at: rect(100, 500, 105, 105), since, stage: Stage::Held };
        let values = press_values(&held, since + Duration::from_millis(250));
        assert_eq!((values.key_index, values.key_center, values.key_size), (52, [152.5, 552.5], [105.0, 105.0]));
        assert!((values.age - 0.25).abs() < 1e-6 && values.released < 0.0);
        let up = Press { stage: Stage::Released { at: since + Duration::from_millis(100) }, ..held };
        assert!((press_values(&up, since + Duration::from_millis(250)).released - 0.15).abs() < 1e-6);
    }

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
            (Stage::Held, Event::Done, None),
            (released, Event::Done, None),
        ] {
            assert_eq!(step(since, stage, event, BUILT_IN_LIFETIME), expected, "{stage:?} on {event:?}");
        }
        let lingering = Lifetime { at_least: Duration::ZERO, linger: Duration::from_millis(250) };
        for (event, expected) in [(Event::Tick(at(349)), Some(released)), (Event::Tick(at(350)), None), (Event::Done, None)] {
            assert_eq!(step(since, released, event, lingering), expected, "{event:?} lingering 250 ms");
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
        let mut presses = Presses::new(BUILT_IN_LIFETIME);
        presses.down(7, rect(0, 0, 10, 10), now);
        presses.down(7, rect(0, 0, 10, 10), now);
        assert_eq!(presses.iter().count(), 1);
        presses.up(7, now + Duration::from_millis(50));
        presses.down(7, rect(0, 0, 10, 10), now + Duration::from_millis(60));
        assert_eq!(presses.iter().count(), 2);
        presses.up(7, now + Duration::from_millis(70));
        assert_eq!(presses.tick(now + Duration::from_millis(500)), [0]);
        assert_eq!(presses.tick(now + Duration::from_millis(520)), [1]);
        assert!(presses.is_empty());
    }

    #[test]
    fn an_effect_can_finish_a_press_early() {
        let now = Instant::now();
        let mut presses = Presses::new(Lifetime { at_least: Duration::ZERO, linger: Duration::from_secs(10) });
        presses.down(3, rect(0, 0, 10, 10), now);
        presses.down(4, rect(0, 0, 10, 10), now);
        presses.finish(0);
        assert_eq!(presses.iter().map(|(layer, press)| (layer, press.key)).collect::<Vec<_>>(), [(1, 4)]);
        presses.finish(0);
        assert_eq!(presses.iter().count(), 1, "a press that's gone stays gone");
    }

    #[test]
    fn a_scripted_effect_sees_its_key_in_its_box() {
        let since = Instant::now();
        let press = Press { key: 9, at: rect(100, 200, 100, 100), since, stage: Stage::Released { at: since + Duration::from_millis(300) } };
        let (area, key) = drawing_area(EffectArea::Key, &press, (960, 540), 0.5).unwrap();
        assert_eq!(area, Rect { x: 0, y: 0, w: 200, h: 250 }, "two keys round it, cut at the top left");
        assert_eq!(key, Area { x: 50.0, y: 100.0, w: 50.0, h: 50.0 });
        let view = press_view(&press, area, key, since + Duration::from_millis(500), 0.5);
        assert_eq!((view.key, view.age, view.released), (9, 0.5, Some(0.2)));
        assert_eq!(view.area, Area { x: 0.0, y: 0.0, w: 400.0, h: 500.0 }, "in panel pixels");
        assert_eq!(view.key_area, Area { x: 100.0, y: 200.0, w: 100.0, h: 100.0 }, "where the key is on the panel");
    }

    #[test]
    fn a_wide_keys_area_stays_around_it() {
        let space = Press { key: 80, at: rect(600, 900, 660, 100), since: Instant::now(), stage: Stage::Held };
        let (area, key) = drawing_area(EffectArea::Key, &space, (960, 540), 0.5).unwrap();
        assert_eq!(area, Rect { x: 200, y: 350, w: 530, h: 190 }, "100 either side, and cut at the bottom");
        assert_eq!(key, Area { x: 100.0, y: 100.0, w: 330.0, h: 50.0 });
    }

    #[test]
    fn a_whole_board_effect_draws_anywhere_with_the_key_where_it_is() {
        let press = Press { key: 9, at: rect(100, 200, 100, 100), since: Instant::now(), stage: Stage::Held };
        let (area, key) = drawing_area(EffectArea::Board, &press, (960, 540), 0.5).unwrap();
        assert_eq!(area, Rect { x: 0, y: 0, w: 960, h: 540 });
        assert_eq!(key, Area { x: 50.0, y: 100.0, w: 50.0, h: 50.0 });
    }

    #[test]
    fn the_sample_neon_trace_lights_its_key_and_spills_onto_the_keys_round_it() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/effects/neon-trace");
        let scratch = std::env::temp_dir().join(format!("glassdeck-neon-trace-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        let deck = glassdeck_package::pack_folder(&folder, &scratch.join("neon-trace.deck")).unwrap();
        deck.write_board(&scratch.join("neon-trace.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
        let mut effect = KeyEffect::scripted(&scratch.join("neon-trace.board"), Variant::Ansi, None, built_in_font()).unwrap();
        let keymap = glassdeck_layout::keymap::Keymap::default_for(Variant::Ansi);
        let h = (0..keymap.keys()).find(|&key| keymap.label(0, key) == "H").unwrap();
        let key = &glassdeck_layout::Layout::new(Variant::Ansi).keys[h];
        let at = PanelRect::rounded(key.x, key.y, key.width, key.height);
        let since = Instant::now();
        let held = Press { key: h as u16, at, since, stage: Stage::Held };
        let lit = effect.draw(&held, since + Duration::from_millis(100), (960, 540), EFFECT_SCALE).unwrap().unwrap();
        assert!(!lit.done);
        assert!(lit.shapes.iter().all(|shape| matches!(shape, Shape::Path { .. })));
        assert_eq!(lit.shapes.len(), 6 + 5, "a dash on G, J, Y, U, B and N, then H's glow, line and dash");
        let curves: usize = lit.shapes.iter().map(|shape| if let Shape::Path { curves, .. } = shape { curves.len() } else { 0 }).sum();
        assert!(curves < 250, "Murrine checks each pixel against every curve of its path, so the outlines are lines and arcs: {curves} curves");
        let up = Press { stage: Stage::Released { at: since + Duration::from_millis(100) }, ..held };
        let faded = effect.draw(&up, since + Duration::from_millis(800), (960, 540), EFFECT_SCALE).unwrap().unwrap();
        assert!(faded.done && faded.shapes.is_empty());
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn the_sample_sparkle_effect_plays_its_sheet_then_finishes() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/effects/sparkle");
        let scratch = std::env::temp_dir().join(format!("glassdeck-sparkle-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        let deck = glassdeck_package::pack_folder(&folder, &scratch.join("sparkle.deck")).unwrap();
        deck.write_board(&scratch.join("sparkle.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
        let mut effect = KeyEffect::scripted(&scratch.join("sparkle.board"), Variant::Ansi, None, built_in_font()).unwrap();
        assert_eq!(effect.lifetime(), Lifetime { at_least: Duration::ZERO, linger: Duration::from_secs_f32(0.6) }, "from its manifest");
        let since = Instant::now();
        let press = Press { key: 30, at: rect(100, 500, 105, 105), since, stage: Stage::Held };
        let first = effect.draw(&press, since, (960, 540), 0.5).unwrap().unwrap();
        assert!(!first.done);
        let [Shape::Bitmap { area, part: Some(_), .. }] = first.shapes.as_slice() else { panic!("one sprite cell, not {:?}", first.shapes) };
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        assert_eq!((area.w, cx, cy), (157.5, 50.0 + 26.25, 105.0 + 26.25), "three key heights, centred on the key, whose area is cut at the left edge");
        let after = effect.draw(&press, since + Duration::from_millis(600), (960, 540), 0.5).unwrap().unwrap();
        assert!(after.done && after.shapes.is_empty());
    }

    #[test]
    fn a_press_lights_its_key_and_its_ring_spreads_and_fades() {
        let since = Instant::now();
        let press = Press { key: 1, at: rect(100, 200, 100, 100), since, stage: Stage::Held };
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
        let press = Press { key: 1, at: rect(100, 200, 100, 100), since: Instant::now(), stage: Stage::Held };
        let (area, shapes) = look(&press, press.since, (960, 540), 0.5).unwrap();
        assert_eq!(area, Rect { x: 0, y: 50, w: 150, h: 150 });
        let [Shape::Rect { area: lit, radius, .. }, Shape::Arc { r, width, .. }] = &shapes[..] else { panic!("{shapes:?}") };
        assert_eq!((lit.x, lit.y, lit.w, *radius, *r, *width), (50.0, 50.0, 50.0, KEY_RADIUS / 2.0, 25.0, RING_WIDTH / 2.0));
    }

    #[test]
    fn a_ring_near_the_edge_is_cut_to_the_screen() {
        let press = Press { key: 0, at: rect(0, 980, 100, 100), since: Instant::now(), stage: Stage::Held };
        let (area, _) = look(&press, press.since, (1920, 1080), 1.0).unwrap();
        assert_eq!(area, Rect { x: 0, y: 880, w: 200, h: 200 });
        assert!(look(&Press { at: rect(3000, 3000, 10, 10), ..press }, press.since, (1920, 1080), 1.0).is_none());
    }
}
