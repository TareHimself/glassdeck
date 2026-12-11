//! The `ui` object `script.on_draw` gets: drawing calls, which only work while it runs. At the top
//! level every call draws a box whose `pivot` sits at its `offset`; `ui:row`, `ui:column` and
//! `ui:stack` lay their children out instead, and `ui:box` gives a laid out box back to draw in by hand.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use glassdeck_luau::{ResourceRef, resource_of};
use glassdeck_package::Resource;
use mlua::{AnyUserData, Function, Table, UserData, UserDataFields, UserDataMethods, Value};
use taffy::prelude::{AvailableSpace, Size};

use crate::draw::{Align, Area, Color, Command, Effect, Filter, MAX_TEXT_PX, Measure, Paint, Shadow, VectorPath};
use crate::layout::{self, Arrange, Inset, Kind, Length, Node, Placement, Rect};
use crate::path::{LuaPath, MAX_REACH};
use crate::sprite::{Sheet, which};
use crate::text::{self, Fit, Overflow};
use crate::vectors::{top_left, vector, xy, xy_or_both};

/// How deep `ui:box`es, and the containers in each, can go. Each level uses more of the stack, which
/// would stop every widget if it ran out.
const MAX_BOXES_DEEP: usize = 8;
const MAX_CONTAINERS_DEEP: usize = 32;
/// The most one draw can record, counted roughly as the memory it takes to lay out and draw. The 100 ms
/// limit alone would let a script record far more than that.
const MAX_DRAW_COST: usize = 8 * 1024 * 1024;
const CALL_COST: usize = 1024;
const TEXT_BYTE_COST: usize = 4;
const GRAPH_VALUE_COST: usize = 16;
/// Each can become many curves, and more for a stroke.
const PATH_ELEMENT_COST: usize = 512;
/// A bar's thickness when nothing sizes it.
const BAR_HEIGHT: f32 = 8.0;
/// A graph's height when nothing sizes it.
const GRAPH_HEIGHT: f32 = 24.0;
/// The size text is measured at to find the size that fills a box.
const FILL_PROBE_PX: f32 = 100.0;
/// Layout rounds each box's edges to whole pixels, which can take up to a pixel off text that fits.
const LAYOUT_ROUNDING_PX: f32 = 1.0;

#[derive(Clone)]
pub struct Ui(Rc<RefCell<UiState>>);

struct UiState {
    width: u32,
    height: u32,
    /// Open while `draw` runs: the widget's scope, then one per `ui:box` being drawn. Drawing at any
    /// other time is an error.
    scopes: Option<Vec<Scope>>,
    /// What this draw has recorded so far, out of `MAX_DRAW_COST`
    cost: usize,
    redraw: bool,
    /// When a playing sprite drawn last time shows its next frame
    redraw_at: Option<Instant>,
    frames: Vec<Function>,
}

/// Where drawing goes in the widget, and how many boxes it's in.
#[derive(Clone, Copy)]
struct Nesting {
    at: (f32, f32),
    boxes: usize,
}

/// Where calls land: a widget or a box, with the containers open in it.
struct Scope {
    size: (f32, f32),
    items: Vec<Item>,
    open: Vec<Open>,
}

/// A container whose callback is still running.
struct Open {
    placement: Placement,
    arrange: Arrange,
    shell: Shell,
    children: Vec<UiNode>,
    /// Where a top-level container sits in its scope.
    pin: Pin,
}

/// Where a top-level box goes once its size is known: its `pivot` (0 its top-left, 1 its bottom-right)
/// at `offset`.
#[derive(Clone, Copy, Default)]
pub struct Pin {
    offset: (f32, f32),
    pivot: (f32, f32),
}

/// What a widget drew, in call order: drawing as it is, text yet to be measured, or a laid out tree.
pub enum Item {
    Draw(Command),
    /// Text in a box of its own, laid out as text in a container is
    BoxedText { text: FlowText, area: Rect },
    /// Text with no box, pinned by its own size once that's measured
    LooseText(LooseText),
    Tree { pin: Pin, space: (f32, f32), root: UiNode },
}

pub struct LooseText {
    text: String,
    px: f32,
    color: Color,
    font: Option<Resource>,
    pin: Pin,
}

type UiNode = Node<Leaf, Shell>;

/// What a container draws of its own: a background, and for a group, what it does to its contents.
#[derive(Clone, Debug, PartialEq)]
pub struct Shell {
    decor: Option<Decor>,
    effect: Option<Effect>,
}

/// A container's own background.
#[derive(Clone, Debug, PartialEq)]
pub struct Decor {
    fill: Option<Paint>,
    stroke: Option<(Color, f32)>,
    radius: f32,
    shadow: Option<Shadow>,
}

/// Something a container lays out.
pub enum Leaf {
    Text(FlowText),
    Image { resource: ResourceRef, radius: f32, filter: Filter },
    /// Cell `index` of `sheet`, counting from 0
    Sprite { sheet: Sheet, index: u32, radius: f32, filter: Filter },
    Bar { fraction: f32, color: Color },
    Graph { values: Vec<f32>, color: Color, fill: Option<Color>, min: Option<f32>, max: Option<f32> },
    Rect(Decor),
    Path { path: Arc<VectorPath>, fill: Option<Paint>, stroke: Option<(Color, f32)> },
    /// Drawn by hand in its laid out box, once the layout is known.
    Box(Function),
}

pub struct FlowText {
    text: String,
    font_size: TextSize,
    color: Color,
    align: Align,
    overflow: Overflow,
    font: Option<Resource>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TextSize {
    Px(f32),
    /// As big as fits the box.
    Fill,
}

/// A natural size, scaled to keep its shape when layout has already fixed one side.
fn keep_aspect((w, h): (f32, f32), known: Size<Option<f32>>) -> (f32, f32) {
    match (known.width, known.height) {
        (Some(kw), None) if w > 0.0 => (kw, kw * h / w),
        (None, Some(kh)) if h > 0.0 => (kh * w / h, kh),
        _ => (w, h),
    }
}

/// The size `ui:box`'s callback gets.
pub struct BoxSize((f32, f32));

/// Runs a `ui:box` callback the way the VM runs any script call, with its time limit.
pub type CallBox<'a> = &'a dyn Fn(&Function, BoxSize) -> Result<()>;

impl UserData for BoxSize {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("size", |_, BoxSize(size)| Ok(vector(*size)));
    }
}

/// Whether a call draws where it says or joins the container being built.
enum Where {
    Top { size: (f32, f32) },
    Flow,
}

impl Ui {
    pub fn new(width: u32, height: u32) -> Self {
        Self(Rc::new(RefCell::new(UiState { width, height, scopes: None, cost: 0, redraw: true, redraw_at: None, frames: Vec::new() })))
    }

    /// Runs `callback` once at the next screen refresh, then redraws.
    pub fn request_frame(&self, callback: Function) {
        self.0.borrow_mut().frames.push(callback);
    }

    pub fn resize(&self, width: u32, height: u32) {
        let mut state = self.0.borrow_mut();
        (state.width, state.height) = (width, height);
    }

    pub fn request_redraw(&self) {
        self.0.borrow_mut().redraw = true;
    }

    /// Whether a redraw was asked for since the last call.
    pub fn take_redraw(&self) -> bool {
        std::mem::take(&mut self.0.borrow_mut().redraw)
    }

    /// Redraws `after` from now, or sooner if something else already asked to.
    fn redraw_after(&self, after: Duration) {
        let at = Instant::now() + after;
        let mut state = self.0.borrow_mut();
        state.redraw_at = Some(state.redraw_at.map_or(at, |earlier| earlier.min(at)));
    }

    pub fn redraw_at(&self) -> Option<Instant> {
        self.0.borrow().redraw_at
    }

    /// Asks for a redraw if a playing sprite's next frame is due by `now`.
    pub fn redraw_if_due(&self, now: Instant) {
        let mut state = self.0.borrow_mut();
        if state.redraw_at.is_some_and(|at| at <= now) {
            state.redraw_at = None;
            state.redraw = true;
        }
    }

    pub fn wants_frame(&self) -> bool {
        !self.0.borrow().frames.is_empty()
    }

    pub fn take_frames(&self) -> Vec<Function> {
        std::mem::take(&mut self.0.borrow_mut().frames)
    }

    /// Runs one draw: `on_draw` records what the script draws, which is then laid out and turned into
    /// drawing, calling each `ui:box`'s callback with its box.
    pub fn run_draw(&self, measure: &mut dyn Measure, call: CallBox, on_draw: impl FnOnce() -> Result<()>) -> Result<Vec<Command>> {
        self.begin_draw();
        let commands = on_draw().and_then(|()| self.finish_draw(measure, call));
        self.end_draw();
        commands
    }

    fn begin_draw(&self) {
        let mut state = self.0.borrow_mut();
        let size = (state.width as f32, state.height as f32);
        state.scopes = Some(vec![Scope { size, items: Vec::new(), open: Vec::new() }]);
        state.cost = 0;
        state.redraw_at = None;
    }

    fn finish_draw(&self, measure: &mut dyn Measure, call: CallBox) -> Result<Vec<Command>> {
        let items = self.scopes_mut(|scopes| scopes.first_mut().map(|scope| std::mem::take(&mut scope.items)))?.unwrap_or_default();
        self.expand(items, Nesting { at: (0.0, 0.0), boxes: 0 }, measure, call)
    }

    fn end_draw(&self) {
        self.0.borrow_mut().scopes = None;
    }

    fn expand(&self, items: Vec<Item>, nesting: Nesting, measure: &mut dyn Measure, call: CallBox) -> Result<Vec<Command>> {
        let Nesting { at, boxes } = nesting;
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::Draw(command) => out.push(command.translated(at)),
                Item::BoxedText { text, area } => out.push(text_in(&text, area, measure)?.translated(at)),
                Item::LooseText(LooseText { text, px, color, font, pin }) => {
                    let natural = (measure.text_width(font.as_ref(), &text, px)?, measure.line_height(font.as_ref(), px)?);
                    let (x, y) = top_left(pin.offset, pin.pivot, natural);
                    out.push(Command::Text { text, x, y, size: px, color, align: Align::Left, fit: None, font }.translated(at));
                }
                Item::Tree { pin, space, root } => {
                    let failed = RefCell::new(None);
                    let rects = layout::lay_out(&root, space, |leaf, known, available| {
                        measure_leaf(leaf, known, available, measure).unwrap_or_else(|e| {
                            failed.borrow_mut().get_or_insert(e);
                            (0.0, 0.0)
                        })
                    })?;
                    if let Some(e) = failed.into_inner() {
                        return Err(e.context("measuring the layout"));
                    }
                    let laid = rects.first().context("the layout has no root")?;
                    let origin = top_left(pin.offset, pin.pivot, (laid.w, laid.h));
                    let nesting = Nesting { at: (at.0 + origin.0, at.1 + origin.1), boxes };
                    let mut rects = rects.into_iter();
                    self.emit(&root, &mut rects, nesting, measure, call, &mut out)?;
                }
            }
        }
        Ok(out)
    }

    fn emit(
        &self,
        node: &UiNode,
        rects: &mut impl Iterator<Item = Rect>,
        nesting: Nesting,
        measure: &mut dyn Measure,
        call: CallBox,
        out: &mut Vec<Command>,
    ) -> Result<()> {
        let laid = rects.next().context("the layout has fewer boxes than the tree")?;
        let Nesting { at, boxes } = nesting;
        let r = Rect { x: laid.x + at.0, y: laid.y + at.1, ..laid };
        let area = Area { x: r.x, y: r.y, w: r.w, h: r.h };
        match node {
            Node::Container { decor: shell, children, .. } => {
                let mut inside = Vec::new();
                if let Some(decor) = &shell.decor {
                    inside.push(Command::Rect { area, fill: decor.fill.clone(), stroke: decor.stroke, radius: decor.radius, shadow: decor.shadow });
                }
                for child in children {
                    self.emit(child, rects, nesting, measure, call, &mut inside)?;
                }
                match shell.effect {
                    Some(effect) => out.push(Command::Group { area, effect, commands: inside }),
                    None => out.extend(inside),
                }
            }
            Node::Leaf { leaf, .. } => match leaf {
                Leaf::Text(text) => out.push(text_in(text, r, measure)?),
                Leaf::Image { resource, radius, filter } => out.push(Command::Image { resource: resource.clone(), area, radius: *radius, filter: *filter }),
                Leaf::Sprite { sheet, index, radius, filter } => out.push(Command::Sprite { sheet: sheet.clone(), index: *index, area, radius: *radius, filter: *filter }),
                Leaf::Bar { fraction, color } => out.push(Command::Bar { fraction: *fraction, area, color: *color }),
                Leaf::Graph { values, color, fill, min, max } => {
                    out.push(Command::Graph { values: values.clone(), area, color: *color, fill: *fill, min: *min, max: *max })
                }
                Leaf::Rect(decor) => out.push(Command::Rect { area, fill: decor.fill.clone(), stroke: decor.stroke, radius: decor.radius, shadow: decor.shadow }),
                Leaf::Path { path, fill, stroke } => out.push(Command::Path { path: Arc::clone(path), area, fill: fill.clone(), stroke: *stroke }),
                Leaf::Box(draw) => {
                    ensure!(boxes < MAX_BOXES_DEEP, "boxes can only be {MAX_BOXES_DEEP} deep");
                    let items = self.in_box(draw, (r.w, r.h), call).context("in ui:box")?;
                    out.extend(self.expand(items, Nesting { at: (r.x, r.y), boxes: boxes + 1 }, measure, call)?);
                }
            },
        }
        Ok(())
    }

    /// Runs a box's callback in a scope of its own, so it draws in the box's coordinates.
    fn in_box(&self, draw: &Function, size: (f32, f32), call: CallBox) -> Result<Vec<Item>> {
        self.scopes_mut(|scopes| scopes.push(Scope { size, items: Vec::new(), open: Vec::new() }))?;
        let result = call(draw, BoxSize(size));
        let scope = self.scopes_mut(|scopes| scopes.pop())?.context("the box's scope is gone")?;
        result?;
        Ok(scope.items)
    }

    fn scopes_mut<T>(&self, change: impl FnOnce(&mut Vec<Scope>) -> T) -> Result<T> {
        let mut state = self.0.borrow_mut();
        let scopes = state.scopes.as_mut().context("drawing has finished")?;
        Ok(change(scopes))
    }

    fn place(&self, method: &str) -> mlua::Result<Where> {
        let state = self.0.borrow();
        let scope = state.scopes.as_ref().and_then(|scopes| scopes.last()).ok_or_else(|| outside(method))?;
        Ok(if scope.open.is_empty() { Where::Top { size: scope.size } } else { Where::Flow })
    }

    /// Adds a call's cost, `more` on top of the least any call costs. Call before recording it.
    fn spend(&self, method: &str, more: usize) -> mlua::Result<()> {
        let mut state = self.0.borrow_mut();
        let cost = state.cost.saturating_add(CALL_COST).saturating_add(more);
        if cost > MAX_DRAW_COST {
            return Err(mlua::Error::runtime(format!("ui:{method}: that's too much to draw at once")));
        }
        state.cost = cost;
        Ok(())
    }

    fn record(&self, method: &str, command: Command) -> mlua::Result<()> {
        self.record_item(method, Item::Draw(command))
    }

    fn record_item(&self, method: &str, item: Item) -> mlua::Result<()> {
        self.spend(method, item_cost(&item))?;
        let mut state = self.0.borrow_mut();
        let scope = state.scopes.as_mut().and_then(|scopes| scopes.last_mut()).ok_or_else(|| outside(method))?;
        scope.items.push(item);
        Ok(())
    }

    fn add_leaf(&self, method: &str, placement: Placement, leaf: Leaf) -> mlua::Result<()> {
        self.spend(method, leaf_cost(&leaf))?;
        let mut state = self.0.borrow_mut();
        let scope = state.scopes.as_mut().and_then(|scopes| scopes.last_mut()).ok_or_else(|| outside(method))?;
        let open = scope.open.last_mut().ok_or_else(|| mlua::Error::runtime(format!("ui:{method}: only inside a row, column or stack")))?;
        open.children.push(Node::Leaf { placement, leaf });
        Ok(())
    }

    /// Runs a container's callback with the container open, then files it with its parent.
    fn container(&self, method: &'static str, kind: Kind, opts: Option<Table>, build: Function) -> mlua::Result<()> {
        let context = self.place(method)?;
        let deep = self.scopes_mut(|scopes| scopes.last().map_or(0, |scope| scope.open.len())).map_err(|_| outside(method))?;
        if deep >= MAX_CONTAINERS_DEEP {
            return Err(mlua::Error::runtime(format!("ui:{method}: rows, columns, stacks and groups can only be {MAX_CONTAINERS_DEEP} deep")));
        }
        let group = method == "group";
        let mut allowed = container_options(&context);
        if group {
            allowed.extend(GROUP_OPTIONS);
        }
        let o = Opts::new(method, opts, &allowed)?;
        let effect = if group { Some(o.effect()?) } else { None };
        let (placement, pin) = match context {
            Where::Top { size } => {
                let (w, h) = o.container_size(size)?;
                (Placement { w, h, ..Placement::default() }, o.pin()?)
            }
            Where::Flow => (o.placement()?, Pin::default()),
        };
        let arrange = Arrange {
            kind,
            gap: o.number("gap", 0.0)?,
            padding: o.padding()?,
            align: o.string("align")?.map(|a| layout::Align::parse(&a)).transpose().map_err(o.wrap())?,
            justify: o.string("justify")?.map(|j| layout::Justify::parse(&j)).transpose().map_err(o.wrap())?,
        };
        let shell = Shell { decor: o.decor(false)?, effect };
        self.spend(method, shell.decor.as_ref().map_or(0, decor_cost))?;
        self.scopes_mut(|scopes| {
            let scope = scopes.last_mut().expect("context found a scope");
            scope.open.push(Open { placement, arrange, shell, children: Vec::new(), pin });
        })
        .map_err(|_| outside(method))?;
        let built = build.call::<()>(());
        let mut state = self.0.borrow_mut();
        let scope = state.scopes.as_mut().and_then(|scopes| scopes.last_mut()).ok_or_else(|| outside(method))?;
        let open = scope.open.pop().ok_or_else(|| mlua::Error::runtime(format!("ui:{method}: its container is gone")))?;
        built?;
        let node = Node::Container { placement: open.placement, arrange: open.arrange, decor: open.shell, children: open.children };
        match scope.open.last_mut() {
            Some(parent) => parent.children.push(node),
            None => scope.items.push(Item::Tree { pin: open.pin, space: scope.size, root: node }),
        }
        Ok(())
    }

    /// `ui.size`: the box being drawn in, else the widget.
    fn size(&self) -> (f32, f32) {
        let state = self.0.borrow();
        state
            .scopes
            .as_ref()
            .and_then(|scopes| scopes.last())
            .map_or((state.width as f32, state.height as f32), |scope| scope.size)
    }
}

fn paint_cost(paint: &Option<Paint>) -> usize {
    match paint {
        Some(Paint::Linear { colors, .. } | Paint::Radial { colors }) => colors.len() * size_of::<Color>(),
        Some(Paint::Solid(_)) | None => 0,
    }
}

fn decor_cost(decor: &Decor) -> usize {
    paint_cost(&decor.fill)
}

fn path_cost(path: &VectorPath, fill: &Option<Paint>) -> usize {
    path.path.elements().len() * PATH_ELEMENT_COST + paint_cost(fill)
}

fn command_cost(command: &Command) -> usize {
    match command {
        Command::Text { text, .. } => text.len() * TEXT_BYTE_COST,
        Command::Graph { values, .. } => values.len() * GRAPH_VALUE_COST,
        Command::Rect { fill, .. } => paint_cost(fill),
        Command::Path { path, fill, .. } => path_cost(path, fill),
        // A group's contents were counted as they were recorded
        Command::Bar { .. } | Command::Image { .. } | Command::Sprite { .. } | Command::Arc { .. } | Command::Group { .. } => 0,
    }
}

fn item_cost(item: &Item) -> usize {
    match item {
        Item::Draw(command) => command_cost(command),
        Item::BoxedText { text, .. } => text.text.len() * TEXT_BYTE_COST,
        Item::LooseText(text) => text.text.len() * TEXT_BYTE_COST,
        // Its contents were counted as they were recorded
        Item::Tree { .. } => 0,
    }
}

fn leaf_cost(leaf: &Leaf) -> usize {
    match leaf {
        Leaf::Text(text) => text.text.len() * TEXT_BYTE_COST,
        Leaf::Graph { values, .. } => values.len() * GRAPH_VALUE_COST,
        Leaf::Rect(decor) => decor_cost(decor),
        Leaf::Path { path, fill, .. } => path_cost(path, fill),
        Leaf::Image { .. } | Leaf::Sprite { .. } | Leaf::Bar { .. } | Leaf::Box(_) => 0,
    }
}

fn outside(method: &str) -> mlua::Error {
    mlua::Error::runtime(format!("ui:{method} only works inside script.on_draw"))
}

/// A leaf's own size, for the layout: `known` sides are already decided by the container.
fn measure_leaf(leaf: &Leaf, known: Size<Option<f32>>, available: Size<AvailableSpace>, measure: &mut dyn Measure) -> Result<(f32, f32)> {
    Ok(match leaf {
        Leaf::Text(FlowText { font_size: TextSize::Fill, .. }) => (known.width.unwrap_or(0.0), known.height.unwrap_or(0.0)),
        Leaf::Text(text @ FlowText { font_size: TextSize::Px(px), .. }) => {
            let font = text.font.as_ref();
            let line = measure.line_height(font, *px)?;
            let natural = measure.text_width(font, &text.text, *px)?;
            match text.overflow {
                Overflow::Wrap { lines, line_height, .. } => {
                    let width = known.width.or(match available.width {
                        AvailableSpace::Definite(w) => Some(w),
                        _ => None,
                    });
                    match width {
                        Some(width) if natural > width => {
                            let fit = Fit { width, overflow: Overflow::Wrap { lines, line_height, height: known.height } };
                            let (measure, failed) = (RefCell::new(measure), RefCell::new(None));
                            let laid = text::lay_out(&text.text, *px, text.align, Some(fit), &|s, p| {
                                measure.borrow_mut().text_width(font, s, p).unwrap_or_else(|e| {
                                    failed.borrow_mut().get_or_insert(e);
                                    0.0
                                })
                            });
                            if let Some(e) = failed.into_inner() {
                                return Err(e.context("wrapping text"));
                            }
                            let rows = laid.lines.len().max(1) as f32;
                            (width, (rows - 1.0) * px * line_height + line)
                        }
                        _ => (natural, line),
                    }
                }
                _ if available.width == AvailableSpace::MinContent => (0.0, line),
                _ => (natural, line),
            }
        }
        Leaf::Image { resource, .. } => match measure.image_size(resource)? {
            None => (0.0, 0.0),
            Some(natural) => keep_aspect(natural, known),
        },
        Leaf::Sprite { sheet, .. } => keep_aspect((sheet.cell.0 as f32, sheet.cell.1 as f32), known),
        Leaf::Bar { .. } => (0.0, BAR_HEIGHT),
        Leaf::Graph { .. } => (0.0, GRAPH_HEIGHT),
        Leaf::Path { path, .. } => keep_aspect(path.natural_size(), known),
        Leaf::Rect(_) | Leaf::Box(_) => (0.0, 0.0),
    })
}

/// Text placed in its laid out box: centred down it, fitted across it, and as big as fits for `"fill"`.
fn text_in(text: &FlowText, r: Rect, measure: &mut dyn Measure) -> Result<Command> {
    let font = text.font.as_ref();
    let px = match text.font_size {
        TextSize::Px(px) => px,
        TextSize::Fill => {
            let line = measure.line_height(font, FILL_PROBE_PX)?;
            let width = measure.text_width(font, &text.text, FILL_PROBE_PX)?;
            let by_height = if line > 0.0 { r.h * FILL_PROBE_PX / line } else { r.h };
            let by_width = if width > 0.0 { r.w * FILL_PROBE_PX / width } else { by_height };
            by_height.min(by_width).clamp(1.0, MAX_TEXT_PX)
        }
    };
    let (y, overflow) = match text.overflow {
        Overflow::Wrap { lines, line_height, .. } => (r.y, Overflow::Wrap { lines, line_height, height: Some(r.h) }),
        other => (r.y + (r.h - measure.line_height(font, px)?) / 2.0, other),
    };
    let natural = measure.text_width(font, &text.text, px)?;
    let width = if natural > r.w && natural - r.w <= LAYOUT_ROUNDING_PX { natural } else { r.w };
    Ok(Command::Text {
        text: text.text.clone(),
        x: r.x,
        y,
        size: px,
        color: text.color,
        align: text.align,
        fit: Some(Fit { width, overflow }),
        font: text.font.clone(),
    })
}

impl UserData for Ui {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("size", |_, ui| Ok(vector(ui.size())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("text", |_, ui, (text, opts): (String, Option<Table>)| match ui.place("text")? {
            Where::Top { .. } => {
                let o = Opts::new("text", opts, TEXT_OPTIONS)?;
                let (font_size, color, font, pin) = (o.font_size()?, o.color("color")?.unwrap_or(Color::WHITE), o.font()?, o.pin()?);
                let item = match o.pair("size")? {
                    Some(size) => {
                        let (x, y) = top_left(pin.offset, pin.pivot, size);
                        let text = FlowText { text, font_size, color, align: o.align()?, overflow: o.text_overflow(font_size)?, font };
                        Item::BoxedText { text, area: Rect { x, y, w: size.0, h: size.1 } }
                    }
                    None => {
                        let TextSize::Px(px) = font_size else {
                            return Err(o.error("font_size \"fill\" needs size, the box it fills".into()));
                        };
                        o.unboxed()?;
                        Item::LooseText(LooseText { text, px, color, font, pin })
                    }
                };
                ui.record_item("text", item)
            }
            Where::Flow => {
                let o = Opts::new("text", opts, &with_placement(FLOW_TEXT_OPTIONS))?;
                let font_size = o.font_size()?;
                let mut placement = o.placement()?;
                placement.shrink = 1.0;
                if font_size == TextSize::Fill && placement.grow == 0.0 {
                    placement.grow = 1.0;
                }
                let leaf = FlowText {
                    text,
                    font_size,
                    color: o.color("color")?.unwrap_or(Color::WHITE),
                    align: o.align()?,
                    overflow: o.text_overflow(font_size)?,
                    font: o.font()?,
                };
                ui.add_leaf("text", placement, Leaf::Text(leaf))
            }
        });
        methods.add_method("rect", |_, ui, opts: Value| match (ui.place("rect")?, options_table("rect", opts)?) {
            (Where::Top { size }, opts) => {
                let o = Opts::new("rect", opts, &with_box(RECT_OPTIONS))?;
                let decor = o.decor(true)?.expect("a rect always has a look");
                ui.record("rect", Command::Rect { area: o.area(size)?, fill: decor.fill, stroke: decor.stroke, radius: decor.radius, shadow: decor.shadow })
            }
            (Where::Flow, opts) => {
                let o = Opts::new("rect", opts, &with_placement(RECT_OPTIONS))?;
                let decor = o.decor(true)?.expect("a rect always has a look");
                ui.add_leaf("rect", o.placement()?, Leaf::Rect(decor))
            }
        });
        methods.add_method("bar", |_, ui, (fraction, opts): (f32, Option<Table>)| match ui.place("bar")? {
            Where::Top { size } => {
                let o = Opts::new("bar", opts, &with_box(&["color"]))?;
                ui.record("bar", Command::Bar { fraction, area: o.area(size)?, color: o.color("color")?.unwrap_or(Color::WHITE) })
            }
            Where::Flow => {
                let o = Opts::new("bar", opts, &with_placement(&["color"]))?;
                let leaf = Leaf::Bar { fraction, color: o.color("color")?.unwrap_or(Color::WHITE) };
                ui.add_leaf("bar", o.placement()?, leaf)
            }
        });
        methods.add_method("graph", |_, ui, (values, opts): (Vec<f32>, Option<Table>)| match ui.place("graph")? {
            Where::Top { size } => {
                let o = Opts::new("graph", opts, &with_box(&["color", "fill", "min", "max"]))?;
                let command = Command::Graph {
                    values,
                    area: o.area(size)?,
                    color: o.color("color")?.unwrap_or(Color::WHITE),
                    fill: o.color("fill")?,
                    min: o.optional_number("min")?,
                    max: o.optional_number("max")?,
                };
                ui.record("graph", command)
            }
            Where::Flow => {
                let o = Opts::new("graph", opts, &with_placement(&["color", "fill", "min", "max"]))?;
                let leaf = Leaf::Graph {
                    values,
                    color: o.color("color")?.unwrap_or(Color::WHITE),
                    fill: o.color("fill")?,
                    min: o.optional_number("min")?,
                    max: o.optional_number("max")?,
                };
                ui.add_leaf("graph", o.placement()?, leaf)
            }
        });
        methods.add_method("image", |_, ui, (handle, opts): (AnyUserData, Option<Table>)| match ui.place("image")? {
            Where::Top { size } => {
                let o = Opts::new("image", opts, &with_box(&["radius", "filter"]))?;
                ui.record("image", Command::Image { resource: resource_of(&handle)?, area: o.area(size)?, radius: o.number("radius", 0.0)?, filter: o.filter()? })
            }
            Where::Flow => {
                let o = Opts::new("image", opts, &with_placement(&["radius", "filter"]))?;
                let leaf = Leaf::Image { resource: resource_of(&handle)?, radius: o.number("radius", 0.0)?, filter: o.filter()? };
                ui.add_leaf("image", o.placement()?, leaf)
            }
        });
        methods.add_method("sprite", |_, ui, (handle, opts): (AnyUserData, Option<Table>)| {
            let sprite = which(&handle)?;
            let picks = if sprite.is_ok() { "time" } else { "frame" };
            let top = ui.place("sprite")?;
            let o = match top {
                Where::Top { .. } => Opts::new("sprite", opts, &with_box(&["radius", "filter", picks]))?,
                Where::Flow => Opts::new("sprite", opts, &with_placement(&["radius", "filter", picks]))?,
            };
            let (frames, frame) = match &sprite {
                Ok(auto) => {
                    let seconds = o.get::<f64>("time")?.ok_or_else(|| o.error("a sprite from sprite.auto needs time = seconds".into()))?;
                    let (frame, left) = auto.at(seconds).map_err(|e| o.error(e))?;
                    ui.redraw_after(left);
                    (&auto.frames, frame)
                }
                Err(manual) => (&manual.frames, manual.index(f64::from(o.number("frame", 1.0)?)).map_err(|e| o.error(e))?),
            };
            let (sheet, index) = frames.cell(frame);
            let radius = o.number("radius", 0.0)?;
            let filter = o.filter()?;
            match top {
                Where::Top { size } => ui.record("sprite", Command::Sprite { sheet, index, area: o.area(size)?, radius, filter }),
                Where::Flow => ui.add_leaf("sprite", o.placement()?, Leaf::Sprite { sheet, index, radius, filter }),
            }
        });
        methods.add_method("path", |_, ui, (shape, opts): (Value, Option<Table>)| {
            let top = matches!(ui.place("path")?, Where::Top { .. });
            let allowed: &[&str] = &["fill", "stroke", "stroke_width", "viewbox"];
            let o = if top {
                Opts::new("path", opts, &with_box(allowed))?
            } else {
                Opts::new("path", opts, &with_placement(allowed))?
            };
            let not_a_path = || o.error("give it a path from path.new, path.circle, path.rect, path.polygon or path.svg".into());
            let shape = shape.as_userdata().ok_or_else(not_a_path)?.borrow::<LuaPath>().map_err(|_| not_a_path())?;
            let path = Arc::new(VectorPath::new(Arc::clone(&shape.path), o.viewbox()?).map_err(o.wrap())?);
            drop(shape);
            let fill = o.paint("fill")?;
            let stroke = o.color("stroke")?.map(|color| o.number("stroke_width", 1.0).map(|width| (color, width))).transpose()?;
            if let Some((_, width)) = stroke
                && f64::from(width) > MAX_REACH
            {
                return Err(o.error(format!("stroke_width: {width} is more than {MAX_REACH}")));
            }
            if fill.is_none() && stroke.is_none() {
                return Err(o.error("give it a fill, a stroke or both".into()));
            }
            match ui.place("path")? {
                Where::Top { size } => ui.record("path", Command::Path { path, area: o.area(size)?, fill, stroke }),
                Where::Flow => ui.add_leaf("path", o.placement()?, Leaf::Path { path, fill, stroke }),
            }
        });
        methods.add_method("arc", |_, ui, (center, r, from, to, opts): (Value, f32, f32, f32, Value)| match ui.place("arc")? {
            Where::Top { .. } => {
                let (cx, cy) = xy(&center).map_err(|e| mlua::Error::runtime(format!("ui:arc: center: {e}")))?;
                let opts = options_table("arc", opts)?;
                if let Some(number) = [r, from, to].into_iter().find(|number| !number.is_finite()) {
                    return Err(mlua::Error::runtime(format!("ui:arc: {number} isn't a number it can use")));
                }
                let o = Opts::new("arc", opts, &["width", "color"])?;
                let command =
                    Command::Arc { cx, cy, r, from, to, width: o.number("width", 6.0)?, color: o.color("color")?.unwrap_or(Color::WHITE) };
                ui.record("arc", command)
            }
            Where::Flow => Err(mlua::Error::runtime("ui:arc needs a box to draw in: put it in ui:box(options, function(box) ... end)")),
        });
        methods.add_method("row", |_, ui, (opts, build): (Option<Table>, Function)| ui.container("row", Kind::Row, opts, build));
        methods.add_method("column", |_, ui, (opts, build): (Option<Table>, Function)| ui.container("column", Kind::Column, opts, build));
        methods.add_method("stack", |_, ui, (opts, build): (Option<Table>, Function)| ui.container("stack", Kind::Stack, opts, build));
        methods.add_method("group", |_, ui, (opts, build): (Option<Table>, Function)| ui.container("group", Kind::Stack, opts, build));
        methods.add_method("box", |_, ui, (opts, draw): (Option<Table>, Function)| match ui.place("box")? {
            Where::Top { .. } => Err(mlua::Error::runtime("ui:box only works inside a row, column or stack; at the top level draw where you like")),
            Where::Flow => {
                let o = Opts::new("box", opts, PLACEMENT_OPTIONS)?;
                ui.add_leaf("box", o.placement()?, Leaf::Box(draw))
            }
        });
    }
}

const TEXT_OPTIONS: &[&str] = &[
    "offset",
    "pivot",
    "size",
    "font_size",
    "color",
    "align",
    "font",
    "overflow",
    "min_font_size",
    "lines",
    "line_height",
    "speed",
    "pause",
];
const FLOW_TEXT_OPTIONS: &[&str] = &["font_size", "color", "align", "font", "overflow", "min_font_size", "lines", "line_height", "speed", "pause"];
const RECT_OPTIONS: &[&str] = &["fill", "stroke", "stroke_width", "radius", "shadow"];
/// Where anything goes at the top level.
const BOX_OPTIONS: &[&str] = &["offset", "pivot", "size"];
/// How anything sits in a row, column or stack.
const PLACEMENT_OPTIONS: &[&str] = &["w", "h", "grow", "position", "left", "top", "right", "bottom"];
const ARRANGE_OPTIONS: &[&str] = &["gap", "padding", "align", "justify", "fill", "stroke", "stroke_width", "radius", "shadow"];

fn with_placement(own: &[&'static str]) -> Vec<&'static str> {
    own.iter().chain(PLACEMENT_OPTIONS).copied().collect()
}

/// A call's options: a table or nothing. Says so plainly when a script passes numbers where they went.
fn options_table(method: &str, value: Value) -> mlua::Result<Option<Table>> {
    match value {
        Value::Nil => Ok(None),
        Value::Table(table) => Ok(Some(table)),
        other => Err(mlua::Error::runtime(format!("ui:{method}: give it an options table, not a {}", other.type_name()))),
    }
}

fn with_box(own: &[&'static str]) -> Vec<&'static str> {
    own.iter().chain(BOX_OPTIONS).copied().collect()
}

/// What only `ui:group` takes, besides a stack's options.
const GROUP_OPTIONS: [&str; 4] = ["alpha", "rotate", "scale", "clip"];

fn container_options(context: &Where) -> Vec<&'static str> {
    match context {
        Where::Top { .. } => with_box(ARRANGE_OPTIONS),
        Where::Flow => with_placement(ARRANGE_OPTIONS),
    }
}

/// Options that only mean something with one `overflow`, and that one.
const OVERFLOW_ONLY: [(&str, &str); 5] =
    [("min_font_size", "shrink"), ("lines", "wrap"), ("line_height", "wrap"), ("speed", "scroll"), ("pause", "scroll")];

/// A call's options table, checked against the names that call takes so typos fail loudly.
struct Opts {
    method: &'static str,
    table: Option<Table>,
}

impl Opts {
    fn new(method: &'static str, table: Option<Table>, allowed: &[&str]) -> mlua::Result<Self> {
        if let Some(table) = &table {
            for pair in table.pairs::<Value, Value>() {
                let (key, _) = pair?;
                let known = key.as_string().is_some_and(|k| allowed.iter().any(|a| k == *a));
                if !known {
                    return Err(mlua::Error::runtime(format!(
                        "ui:{method}: unknown option {}; it takes {}",
                        key.to_string()?,
                        allowed.join(", ")
                    )));
                }
            }
        }
        Ok(Self { method, table })
    }

    fn get<T: mlua::FromLua>(&self, key: &str) -> mlua::Result<Option<T>> {
        match &self.table {
            Some(table) => table.get::<Option<T>>(key).map_err(|e| self.error(format!("{key}: {e}"))),
            None => Ok(None),
        }
    }

    fn optional_number(&self, key: &str) -> mlua::Result<Option<f32>> {
        match self.get::<f32>(key)? {
            Some(number) if !number.is_finite() => Err(self.error(format!("{key}: {number} isn't a number it can use"))),
            number => Ok(number),
        }
    }

    fn text_size(&self, key: &str) -> mlua::Result<Option<f32>> {
        match self.optional_number(key)? {
            Some(px) if px > MAX_TEXT_PX => Err(self.error(format!("{key}: {px} is more than {MAX_TEXT_PX}"))),
            px => Ok(px),
        }
    }

    /// `font_size`: pixels, 16 by default, or `"fill"` for as big as fits the text's box.
    fn font_size(&self) -> mlua::Result<TextSize> {
        match self.get::<Value>("font_size")? {
            Some(Value::String(s)) if s.to_str()?.as_ref() == "fill" => Ok(TextSize::Fill),
            Some(Value::String(s)) => Err(self.error(format!("font_size {:?} is not a number or \"fill\"", s.to_str()?.as_ref()))),
            _ => Ok(TextSize::Px(self.text_size("font_size")?.unwrap_or(16.0))),
        }
    }

    fn number(&self, key: &str, default: f32) -> mlua::Result<f32> {
        Ok(self.optional_number(key)?.unwrap_or(default))
    }

    fn filter(&self) -> mlua::Result<Filter> {
        Ok(self.string("filter")?.map(|name| Filter::parse(&name)).transpose().map_err(self.wrap())?.unwrap_or_default())
    }

    fn string(&self, key: &str) -> mlua::Result<Option<String>> {
        self.get::<String>(key)
    }

    fn align(&self) -> mlua::Result<Align> {
        Ok(self.string("align")?.map(|a| Align::parse(&a)).transpose().map_err(self.wrap())?.unwrap_or(Align::Left))
    }

    /// `font`: a .ttf or .otf from `script.resources`.
    fn font(&self) -> mlua::Result<Option<Resource>> {
        match self.get::<AnyUserData>("font")? {
            None => Ok(None),
            Some(handle) => match resource_of(&handle)? {
                ResourceRef::Packaged(resource) => Ok(Some(resource)),
                live @ ResourceRef::Live(_) => Err(self.error(format!("font: {live} can't be a font; bundle it and use script.resources"))),
            },
        }
    }

    /// How text overflows its box; ellipsis when `overflow` isn't given.
    fn text_overflow(&self, font_size: TextSize) -> mlua::Result<Overflow> {
        let name = self.string("overflow")?.unwrap_or_else(|| "ellipsis".into());
        self.check_overflow_only(&name)?;
        if font_size == TextSize::Fill && name == "wrap" {
            return Err(self.error("font_size \"fill\" can't wrap: it already picks the size that fits on one line".into()));
        }
        self.overflow(&name, None)
    }

    /// Text with no box has nothing to line up in or overflow.
    fn unboxed(&self) -> mlua::Result<()> {
        for key in ["align", "overflow"].into_iter().chain(OVERFLOW_ONLY.map(|(key, _)| key)) {
            if self.get::<Value>(key)?.is_some_and(|v| !v.is_nil()) {
                return Err(self.error(format!("{key} needs size, the box the text goes in")));
            }
        }
        Ok(())
    }

    fn overflow(&self, name: &str, height: Option<f32>) -> mlua::Result<Overflow> {
        Ok(match name {
            "ellipsis" => Overflow::Ellipsis,
            "shrink" => Overflow::Shrink { min_font_size: self.text_size("min_font_size")? },
            "wrap" => Overflow::Wrap { lines: self.get::<u32>("lines")?, line_height: self.number("line_height", 1.2)?, height },
            "scroll" => Overflow::Scroll { speed: self.number("speed", 30.0)?, pause: self.number("pause", 1.5)? },
            "clip" => Overflow::Clip,
            other => return Err(self.error(format!("overflow {other:?} is not ellipsis, shrink, wrap, scroll or clip"))),
        })
    }

    fn check_overflow_only(&self, chosen: &str) -> mlua::Result<()> {
        for (key, mode) in OVERFLOW_ONLY {
            if mode != chosen && self.get::<Value>(key)?.is_some_and(|v| !v.is_nil()) {
                return Err(self.error(format!("{key} only works with overflow = \"{mode}\"")));
            }
        }
        Ok(())
    }

    /// A group's `alpha` (0 to 1), `rotate` (degrees clockwise), `scale` and `clip`.
    fn effect(&self) -> mlua::Result<Effect> {
        let alpha = self.number("alpha", 1.0)?;
        if !(0.0..=1.0).contains(&alpha) {
            return Err(self.error(format!("alpha: {alpha} isn't between 0 and 1")));
        }
        let scale = self.number("scale", 1.0)?;
        if scale <= 0.0 {
            return Err(self.error(format!("scale: {scale} isn't above 0")));
        }
        Ok(Effect { alpha, rotate: self.number("rotate", 0.0)?, scale, clip: self.get::<bool>("clip")?.unwrap_or(false) })
    }

    /// `shadow = { color, blur, offset }`, each optional: half-transparent black, 8 pixels of blur, not moved.
    fn shadow(&self) -> mlua::Result<Option<Shadow>> {
        let Some(table) = self.get::<Table>("shadow")? else { return Ok(None) };
        let inner = Opts::new(self.method, Some(table), &["color", "blur", "offset"])?;
        let color = inner.color("color")?.unwrap_or(Color { r: 0, g: 0, b: 0, a: 128 });
        let blur = inner.number("blur", 8.0)?;
        if blur < 0.0 {
            return Err(self.error("shadow: blur can't be below 0".into()));
        }
        Ok(Some(Shadow { color, blur, offset: inner.point("offset")?.unwrap_or_default() }))
    }

    /// `viewbox = { offset, size }`: the part of the path's own coordinates fitted to its box.
    fn viewbox(&self) -> mlua::Result<Option<[f64; 4]>> {
        let Some(table) = self.get::<Table>("viewbox")? else { return Ok(None) };
        let inner = Opts::new(self.method, Some(table), &["offset", "size"])?;
        let (x, y) = inner.point("offset")?.unwrap_or_default();
        let (w, h) = inner.pair("size")?.ok_or_else(|| self.error("viewbox: give it a size, such as { size = vector.create(24, 24) }".into()))?;
        Ok(Some([x, y, w, h].map(f64::from)))
    }

    /// A colour, or a gradient from `color.linear` or `color.radial`.
    fn paint(&self, key: &str) -> mlua::Result<Option<Paint>> {
        let colour = |value: Value| self.colour_of(key, value);
        match self.get::<Value>(key)? {
            None | Some(Value::Nil) => Ok(None),
            Some(Value::Table(gradient)) => {
                let kind = gradient.get::<String>("kind")?;
                if kind != "linear" && kind != "radial" {
                    return Err(self.error(format!("{key}: {kind:?} isn't a gradient; make one with color.linear or color.radial")));
                }
                let colors = gradient.get::<Vec<Value>>("colors")?.into_iter().map(colour).collect::<mlua::Result<Vec<Color>>>()?;
                if colors.len() < 2 {
                    return Err(self.error(format!("{key}: a gradient needs two colours or more")));
                }
                Ok(Some(match kind.as_str() {
                    "linear" => Paint::Linear { colors, angle: gradient.get::<Option<f32>>("angle")?.unwrap_or(180.0) },
                    _ => Paint::Radial { colors },
                }))
            }
            Some(value) => colour(value).map(|c| Some(c.into())),
        }
    }

    fn color(&self, key: &str) -> mlua::Result<Option<Color>> {
        match self.get::<Value>(key)? {
            None | Some(Value::Nil) => Ok(None),
            Some(value) => self.colour_of(key, value).map(Some),
        }
    }

    fn colour_of(&self, key: &str, value: Value) -> mlua::Result<Color> {
        let v = glassdeck_luau::color::colour(key, value).map_err(|e| self.error(e))?;
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        Ok(Color { r: byte(v.x()), g: byte(v.y()), b: byte(v.z()), a: byte(v.w()) })
    }

    /// A vector option's x and y.
    fn point(&self, key: &str) -> mlua::Result<Option<(f32, f32)>> {
        match self.get::<Value>(key)? {
            None | Some(Value::Nil) => Ok(None),
            Some(value) => xy(&value).map(Some).map_err(|e| self.error(format!("{key}: {e}"))),
        }
    }

    /// A vector option, or one number for both x and y.
    fn pair(&self, key: &str) -> mlua::Result<Option<(f32, f32)>> {
        match self.get::<Value>(key)? {
            None | Some(Value::Nil) => Ok(None),
            Some(value) => xy_or_both(&value).map(Some).map_err(|e| self.error(format!("{key}: {e}"))),
        }
    }

    /// `offset` and `pivot`: where a top-level box goes once its size is known.
    fn pin(&self) -> mlua::Result<Pin> {
        Ok(Pin { offset: self.point("offset")?.unwrap_or_default(), pivot: self.pair("pivot")?.unwrap_or_default() })
    }

    /// `offset`, `pivot` and `size`: a box whose pivot sits at its offset, the whole of `whole` by default.
    fn area(&self, whole: (f32, f32)) -> mlua::Result<Area> {
        let size = self.pair("size")?.unwrap_or(whole);
        let pin = self.pin()?;
        let (x, y) = top_left(pin.offset, pin.pivot, size);
        Ok(Area { x, y, w: size.0, h: size.1 })
    }

    /// A top-level container's `size`: a number, a vector, or `"fit"` for its contents' size. The whole of
    /// `whole` by default.
    fn container_size(&self, whole: (f32, f32)) -> mlua::Result<(Length, Length)> {
        match self.get::<Value>("size")? {
            Some(Value::String(s)) if s.to_str()?.as_ref() == "fit" => Ok((Length::Fit, Length::Fit)),
            Some(Value::String(s)) => Err(self.error(format!("size {:?} is not a number, a vector or \"fit\"", s.to_str()?.as_ref()))),
            _ => {
                let (w, h) = self.pair("size")?.unwrap_or(whole);
                Ok((Length::Px(w), Length::Px(h)))
            }
        }
    }

    /// A number of pixels, `"50%"` or `"fit"`.
    fn length(&self, key: &str) -> mlua::Result<Option<Length>> {
        match self.get::<Value>(key)? {
            None | Some(Value::Nil) => Ok(None),
            Some(Value::String(text)) => Length::parse_text(&text.to_str()?).map(Some).map_err(|e| self.error(format!("{key}: {e:#}"))),
            Some(_) => Ok(Some(Length::Px(self.number(key, 0.0)?))),
        }
    }

    /// How the element sits in its row, column or stack.
    fn placement(&self) -> mlua::Result<Placement> {
        let absolute = match self.string("position")?.as_deref() {
            None => {
                if let Some(key) = ["left", "top", "right", "bottom"].into_iter().find(|key| self.get::<Value>(key).is_ok_and(|v| v.is_some())) {
                    return Err(self.error(format!("{key} only works with position = \"absolute\" inside a row, column or stack")));
                }
                None
            }
            Some("absolute") => Some(Inset {
                left: self.optional_number("left")?,
                top: self.optional_number("top")?,
                right: self.optional_number("right")?,
                bottom: self.optional_number("bottom")?,
            }),
            Some(other) => return Err(self.error(format!("position {other:?} is not \"absolute\""))),
        };
        Ok(Placement {
            w: self.length("w")?.unwrap_or(Length::Fit),
            h: self.length("h")?.unwrap_or(Length::Fit),
            grow: self.number("grow", 0.0)?,
            absolute,
            ..Placement::default()
        })
    }

    /// `padding`: one number for every side, or `{ top, right, bottom, left }`.
    fn padding(&self) -> mlua::Result<[f32; 4]> {
        match self.get::<Value>("padding")? {
            None | Some(Value::Nil) => Ok([0.0; 4]),
            Some(Value::Table(sides)) => {
                let side = |name: &str| -> mlua::Result<f32> {
                    Ok(sides.get::<Option<f32>>(name).map_err(|e| self.error(format!("padding.{name}: {e}")))?.unwrap_or(0.0))
                };
                for pair in sides.pairs::<Value, Value>() {
                    let (key, _) = pair?;
                    if !key.as_string().is_some_and(|k| ["top", "right", "bottom", "left"].iter().any(|s| k == *s)) {
                        return Err(self.error(format!("padding: unknown side {}; it takes top, right, bottom, left", key.to_string()?)));
                    }
                }
                Ok([side("top")?, side("right")?, side("bottom")?, side("left")?])
            }
            Some(_) => Ok([self.number("padding", 0.0)?; 4]),
        }
    }

    /// A rect's fill and stroke (white when it has neither), or a container's background if it has one.
    fn decor(&self, always: bool) -> mlua::Result<Option<Decor>> {
        let (fill, stroke, shadow) = (self.paint("fill")?, self.color("stroke")?, self.shadow()?);
        let stroke = stroke.map(|color| self.number("stroke_width", 2.0).map(|width| (color, width))).transpose()?;
        if fill.is_none() && stroke.is_none() && shadow.is_none() && !always {
            return Ok(None);
        }
        let fill = if fill.is_none() && stroke.is_none() && shadow.is_none() { Some(Color::WHITE.into()) } else { fill };
        Ok(Some(Decor { fill, stroke, radius: self.number("radius", 0.0)?, shadow }))
    }

    fn error(&self, message: String) -> mlua::Error {
        mlua::Error::runtime(format!("ui:{}: {message}", self.method))
    }

    fn wrap(&self) -> impl Fn(anyhow::Error) -> mlua::Error + '_ {
        |e| self.error(format!("{e:#}"))
    }
}

#[cfg(test)]
mod tests {
    use mlua::Lua;

    use super::*;

    /// Every glyph half as wide as the text is tall, and lines exactly as tall.
    struct Fixed;

    impl Measure for Fixed {
        fn text_width(&mut self, _: Option<&Resource>, text: &str, px: f32) -> Result<f32> {
            Ok(text.chars().count() as f32 * px / 2.0)
        }
        fn line_height(&mut self, _: Option<&Resource>, px: f32) -> Result<f32> {
            Ok(px)
        }
        fn image_size(&mut self, _: &ResourceRef) -> Result<Option<(f32, f32)>> {
            Ok(None)
        }
    }

    /// Measures text with a space in it, but not the words wrapping splits it into.
    struct SpacedOnly;

    impl Measure for SpacedOnly {
        fn text_width(&mut self, font: Option<&Resource>, text: &str, px: f32) -> Result<f32> {
            ensure!(text.contains(' '), "can't measure {text:?}");
            Fixed.text_width(font, text, px)
        }
        fn line_height(&mut self, font: Option<&Resource>, px: f32) -> Result<f32> {
            Fixed.line_height(font, px)
        }
        fn image_size(&mut self, resource: &ResourceRef) -> Result<Option<(f32, f32)>> {
            Fixed.image_size(resource)
        }
    }

    fn draw(on_draw: &str) -> Result<Vec<Command>> {
        draw_measured(&mut Fixed, on_draw)
    }

    fn draw_measured(measure: &mut dyn Measure, on_draw: &str) -> Result<Vec<Command>> {
        let lua = Lua::new();
        lua.globals().set("color", glassdeck_luau::color::color_api(&lua)?).map_err(|e| anyhow::anyhow!("{e}"))?;
        lua.globals().set("path", crate::path::path_api(&lua)?).map_err(|e| anyhow::anyhow!("{e}"))?;
        let ui = Ui::new(100, 40);
        let draw: Function = lua.load(format!("return function(ui) {on_draw} end")).eval().map_err(|e| anyhow::anyhow!("{e}"))?;
        let call: CallBox = &|f, size| f.call::<()>(size).map_err(|e| anyhow::anyhow!("{e}"));
        ui.run_draw(measure, call, || draw.call::<()>(ui.clone()).map_err(|e| anyhow::anyhow!("{e}")))
    }

    fn areas(commands: &[Command]) -> Vec<(f32, f32, f32, f32)> {
        commands
            .iter()
            .map(|c| match c {
                Command::Rect { area, .. }
                | Command::Bar { area, .. }
                | Command::Image { area, .. }
                | Command::Sprite { area, .. }
                | Command::Graph { area, .. }
                | Command::Path { area, .. }
                | Command::Group { area, .. } => {
                    (area.x, area.y, area.w, area.h)
                }
                Command::Text { x, y, size, fit, .. } => (*x, *y, fit.map_or(0.0, |f| f.width), *size),
                Command::Arc { cx, cy, r, .. } => (*cx, *cy, *r, *r),
            })
            .collect()
    }

    fn error(on_draw: &str) -> String {
        format!("{:#}", draw(on_draw).expect_err("it should fail"))
    }

    #[test]
    fn top_level_drawing_is_where_it_says() {
        let commands = draw("ui:rect({ offset = vector.create(1, 2), size = vector.create(3, 4), fill = color.hex('#ff0000') }); ui:text('hi', { offset = vector.create(5, 6) })").unwrap();
        assert_eq!(areas(&commands), [(1.0, 2.0, 3.0, 4.0), (5.0, 6.0, 0.0, 16.0)]);
    }

    #[test]
    fn a_pivot_puts_that_point_of_the_box_at_the_offset() {
        let commands = draw(
            "ui:rect({ offset = ui.size / 2, pivot = 0.5, size = 10, fill = color.hex('#ff0000') })
             ui:rect({ offset = ui.size, pivot = vector.create(1, 1), size = vector.create(20, 4), fill = color.hex('#ff0000') })
             ui:rect({ fill = color.hex('#ff0000') })",
        )
        .unwrap();
        assert_eq!(areas(&commands), [(45.0, 15.0, 10.0, 10.0), (80.0, 36.0, 20.0, 4.0), (0.0, 0.0, 100.0, 40.0)]);
    }

    #[test]
    fn text_without_a_size_is_pinned_by_its_measured_size() {
        let commands = draw("ui:text('abcd', { offset = vector.create(50, 20), pivot = 0.5, font_size = 10 })").unwrap();
        let [Command::Text { x, y, size, fit: None, align: Align::Left, .. }] = &commands[..] else { panic!("one unfitted text: {commands:?}") };
        assert_eq!((*x, *y, *size), (40.0, 15.0, 10.0), "20 wide and 10 tall, centred on (50, 20)");
    }

    #[test]
    fn text_with_a_size_fits_in_that_box() {
        let commands = draw(
            "ui:text('abc', { offset = vector.create(100, 0), pivot = vector.create(1, 0), size = vector.create(40, 20), font_size = 10, align = 'right' })
             ui:text('abc', { size = vector.create(40, 20), font_size = 'fill' })",
        )
        .unwrap();
        assert!(matches!(&commands[0], Command::Text { x: 60.0, y: 5.0, size: 10.0, align: Align::Right, fit: Some(Fit { width: 40.0, .. }), .. }), "{commands:?}");
        assert!(matches!(&commands[1], Command::Text { size, .. } if *size == 20.0), "as big as fits 20 tall: {commands:?}");
    }

    #[test]
    fn text_that_fits_keeps_its_width_when_layout_rounds_its_box() {
        let commands = draw("ui:row({}, function() ui:rect({ w = 0.6, fill = color.hex('#ffffff') }) ui:text('abc', { font_size = 3 }) end)").unwrap();
        let Command::Text { fit: Some(fit), .. } = &commands[1] else { panic!("the text is fitted: {commands:?}") };
        assert!(fit.width >= 4.5, "three glyphs 1.5 wide get at least 4.5, not {}", fit.width);
    }

    #[test]
    fn a_row_places_its_children_in_turn() {
        let commands = draw(
            "ui:row({ offset = vector.create(10, 0), size = vector.create(90, 40), padding = 2, gap = 4, align = 'start' }, function()
                ui:rect({ w = 10, h = 5 })
                ui:rect({ w = '25%', h = 5 })
                ui:rect({ grow = 1, h = 5 })
            end)",
        )
        .unwrap();
        assert_eq!(areas(&commands), [(12.0, 2.0, 10.0, 5.0), (26.0, 2.0, 22.0, 5.0), (52.0, 2.0, 46.0, 5.0)]);
    }

    #[test]
    fn a_container_that_fits_its_contents_is_pinned_by_its_laid_out_size() {
        let commands = draw("ui:row({ offset = ui.size, pivot = 1, size = 'fit', padding = 1 }, function() ui:rect({ w = 10, h = 5 }) end)").unwrap();
        assert_eq!(areas(&commands), [(89.0, 34.0, 10.0, 5.0)], "a 12 by 7 row in the bottom-right corner");
    }

    #[test]
    fn a_stack_layers_its_children_over_its_background_in_call_order() {
        let commands = draw(
            "ui:stack({ fill = color.hex('#000000'), radius = 4 }, function()
                ui:rect({ grow = 1 })
                ui:rect({ position = 'absolute', right = 2, bottom = 3, w = 6, h = 6 })
                ui:rect({ position = 'absolute', left = 1, top = 2, w = 6, h = 6 })
            end)",
        )
        .unwrap();
        assert_eq!(areas(&commands), [(0.0, 0.0, 100.0, 40.0), (0.0, 0.0, 100.0, 40.0), (92.0, 31.0, 6.0, 6.0), (1.0, 2.0, 6.0, 6.0)]);
        assert!(matches!(commands[0], Command::Rect { radius: 4.0, .. }));
    }

    #[test]
    fn a_box_draws_in_its_own_coordinates() {
        let commands = draw(
            "ui:column({ padding = 5 }, function()
                ui:box({ w = 20, h = 10 }, function(box)
                    ui:rect({ size = box.size })
                    ui:rect({ offset = vector.one, size = vector.create(ui.size.x - 2, 2) })
                end)
            end)",
        )
        .unwrap();
        assert_eq!(areas(&commands), [(5.0, 5.0, 20.0, 10.0), (6.0, 6.0, 18.0, 2.0)]);
    }

    #[test]
    fn a_shadow_moves_by_its_offset() {
        let commands = draw("ui:rect({ fill = color.hex('#ffffff'), shadow = { offset = vector.create(2, 3), blur = 4 } })").unwrap();
        assert!(matches!(&commands[0], Command::Rect { shadow: Some(Shadow { offset: (2.0, 3.0), blur: 4.0, .. }), .. }), "{commands:?}");
    }

    #[test]
    fn fill_text_takes_the_largest_size_that_fits() {
        let tall = draw("ui:column({}, function() ui:text('abcd', { font_size = 'fill' }) end)").unwrap();
        assert!(matches!(tall[0], Command::Text { size, .. } if size == 40.0));
        let wide = draw("ui:column({}, function() ui:text('abcdefghij', { font_size = 'fill' }) end)").unwrap();
        assert!(matches!(wide[0], Command::Text { size, .. } if size == 20.0));
    }

    #[test]
    fn text_in_a_row_fits_its_measured_width_and_centres_down_it() {
        let commands = draw("ui:row({ size = vector.create(100, 20), align = 'stretch' }, function() ui:text('abc', { font_size = 10 }) end)").unwrap();
        assert!(matches!(&commands[0], Command::Text { x: 0.0, y: 5.0, fit: Some(Fit { width: 15.0, .. }), .. }));
    }

    #[test]
    fn text_that_cant_be_measured_while_wrapping_is_an_error() {
        let error = draw_measured(&mut SpacedOnly, "ui:column({ size = vector.create(20, 40) }, function() ui:text('aaaa bbbb', { font_size = 10, overflow = 'wrap' }) end)")
            .expect_err("the words can't be measured");
        assert!(format!("{error:#}").contains("can't measure"), "{error:#}");
    }

    #[test]
    fn layout_mistakes_fail_loudly() {
        assert!(error("ui:box({}, function() end)").contains("only works inside a row, column or stack"));
        assert!(error("ui:row({}, function() ui:text('hi', { left = 3 }) end)").contains("left only works with position = \"absolute\""));
        assert!(error("ui:row({}, function() ui:text('hi', { offset = vector.zero }) end)").contains("unknown option offset"));
        assert!(error("ui:row({ justify = 'middle' }, function() end)").contains("middle"));
        assert!(error("ui:row({ size = 'half' }, function() end)").contains("\"fit\""));
        assert!(error("ui:row({ w = 10 }, function() end)").contains("unknown option w"));
        assert!(error("ui:column({}, function() ui:arc(vector.one, 1, 0, 1) end)").contains("ui:box"));
        assert!(error("ui:row({ grow = 1 }, function() end)").contains("unknown option grow"));
    }

    #[test]
    fn point_and_size_mistakes_fail_loudly() {
        assert!(error("ui:rect({ offset = 3, fill = color.hex('#ff0000') })").contains("offset: give it a vector"));
        assert!(error("ui:rect({ size = 'big', fill = color.hex('#ff0000') })").contains("size: give it a number or a vector"));
        assert!(error("ui:rect({ pivot = vector.create(0/0, 0), fill = color.hex('#ff0000') })").contains("pivot:"));
        assert!(error("ui:rect(1, 2, 3, 4)").contains("ui:rect: give it an options table, not a"));
        assert!(error("ui:arc(50, 20, 10, 0, 90)").contains("center: give it a vector"));
        assert!(error("ui:rect({ shadow = { x = 2 } })").contains("unknown option x"));
    }

    #[test]
    fn text_mistakes_fail_loudly() {
        assert!(error("ui:text('hi', { font_size = 'fill' })").contains("needs size"));
        assert!(error("ui:text('hi', { align = 'center' })").contains("align needs size"));
        assert!(error("ui:text('hi', { overflow = 'wrap' })").contains("overflow needs size"));
        assert!(error("ui:text('hi', { min_font_size = 4 })").contains("min_font_size"));
        assert!(error("ui:text('hi', { size = vector.create(20, 10), font_size = 'fill', overflow = 'wrap' })").contains("can't wrap"));
        assert!(error("ui:text('hi', { size = 12, x = 0 })").contains("unknown option x"));
    }

    #[test]
    fn a_path_fits_its_viewbox_to_its_box() {
        let commands = draw(
            "ui:path(path.new():move(vector.zero):line(vector.create(24, 24)), {
                stroke = color.hex('#ffffff'), viewbox = { size = 24 }, offset = vector.create(10, 5), size = vector.create(48, 24) })",
        )
        .unwrap();
        let [Command::Path { path, area, stroke, .. }] = &commands[..] else { panic!("one path: {commands:?}") };
        assert_eq!(*area, Area { x: 10.0, y: 5.0, w: 48.0, h: 24.0 });
        assert_eq!(*stroke, Some((Color::WHITE, 1.0)));
        let ends: Vec<(f64, f64)> = path.placed(*area).unwrap().elements().iter().filter_map(|e| e.end_point()).map(|p| (p.x, p.y)).collect();
        assert_eq!(ends, [(10.0, 5.0), (58.0, 29.0)], "the viewbox's corners land on the box's");
    }

    #[test]
    fn a_path_in_a_row_takes_its_viewboxs_size() {
        let commands =
            draw("ui:row({ align = 'start' }, function() ui:path(path.rect(vector.zero, 10), { fill = color.hex('#ff0000'), viewbox = { size = vector.create(30, 20) } }) end)").unwrap();
        assert_eq!(areas(&commands), [(0.0, 0.0, 30.0, 20.0)]);
        let commands = draw("ui:row({ align = 'start' }, function() ui:path(path.circle(vector.create(8, 6), 4), { fill = color.hex('#ff0000') }) end)").unwrap();
        assert_eq!(areas(&commands), [(0.0, 0.0, 12.0, 10.0)], "without a viewbox, out to its far edges");
    }

    #[test]
    fn paths_are_built_with_chained_calls() {
        let commands = draw(
            "local v = vector.create
             local p = path.new():move(v(0, 0)):line(v(10, 0)):quad(v(15, 5), v(10, 10)):cubic(v(8, 12), v(2, 12), v(0, 10)):close()
             ui:path(p, { fill = color.hex('#ffffff') })
             ui:path(path.new():arc(v(20, 20), 10, 0, 90), { stroke = color.hex('#ffffff') })
             ui:path(path.polygon({ v(0, 0), v(10, 0), v(5, 8) }), { fill = color.hex('#ffffff') })
             ui:path(path.svg('M0 0 L4 4 Z'), { fill = color.hex('#ffffff') })
             ui:path(path.rect(v(2, 3), v(10, 4)), { fill = color.hex('#ffffff'), viewbox = { offset = v(2, 3), size = v(10, 4) } })",
        )
        .unwrap();
        let paths: Vec<&VectorPath> = commands.iter().map(|c| if let Command::Path { path, .. } = c { &**path } else { panic!("paths: {c:?}") }).collect();
        assert_eq!(paths[0].path.elements().len(), 5, "move, line, quad, cubic and close");
        let ends: Vec<(i32, i32)> = paths[1].path.elements().iter().filter_map(|e| e.end_point()).map(|p| (p.x.round() as i32, p.y.round() as i32)).collect();
        assert_eq!(ends.first(), Some(&(20, 10)), "an arc starts at 12 o'clock");
        assert_eq!(ends.last(), Some(&(30, 20)), "and turns clockwise to 3 o'clock");
        assert_eq!(paths[2].path.elements().len(), 4);
        assert_eq!(paths[3].path.elements().len(), 3);
        let Command::Path { area, .. } = &commands[4] else { unreachable!() };
        let corners: Vec<(f64, f64)> = paths[4].placed(*area).unwrap().elements().iter().filter_map(|e| e.end_point()).map(|p| (p.x, p.y)).collect();
        assert!(corners.contains(&(0.0, 0.0)) && corners.contains(&(100.0, 40.0)), "a rect at (2, 3), 10 by 4, fills its viewbox: {corners:?}");
    }

    #[test]
    fn fills_take_a_colour_or_a_gradient() {
        let commands = draw(
            "ui:rect({ fill = color.linear({ color.hex('#ff0000'), color.rgb(0, 0, 255) }, 90) })
             ui:rect({ fill = color.radial({ color.hex('#ffffff'), color.hex('#00000000') }) })
             ui:rect({ fill = color.hsv(120, 1, 1) })",
        )
        .unwrap();
        let fills: Vec<Option<Paint>> = commands.into_iter().map(|c| if let Command::Rect { fill, .. } = c { fill } else { None }).collect();
        let red = Color { r: 255, g: 0, b: 0, a: 255 };
        let blue = Color { r: 0, g: 0, b: 255, a: 255 };
        assert_eq!(fills[0], Some(Paint::Linear { colors: vec![red, blue], angle: 90.0 }));
        assert_eq!(fills[1], Some(Paint::Radial { colors: vec![Color::WHITE, Color { r: 0, g: 0, b: 0, a: 0 }] }));
        assert_eq!(fills[2], Some(Paint::Solid(Color { r: 0, g: 255, b: 0, a: 255 })));
    }

    #[test]
    fn gradient_mistakes_fail_loudly() {
        assert!(error("ui:rect({ fill = color.linear({ color.hex('#ff0000') }) })").contains("two colours or more"));
        assert!(error("ui:rect({ fill = color.linear({ color.hex('#ff0000'), 3 }) })").contains("not a number"));
        assert!(error("ui:rect({ fill = { kind = 'conic', colors = { color.hex('#fff'), color.hex('#000') } } })").contains("isn't a gradient"));
        assert!(error("ui:rect({ fill = true })").contains("a colour is a Color, not a boolean"));
    }

    #[test]
    fn hex_strings_are_not_colours() {
        for options in ["{ fill = '#ff0000' }", "{ stroke = '#ffffff' }", "{ shadow = { color = '#000000' } }"] {
            let error = error(&format!("ui:rect({options})"));
            assert!(error.contains("such as color.hex(\"#ffffff\"), not a string"), "{options}: {error}");
        }
        assert!(error("ui:text('hi', { color = '#ffffff' })").contains("color: a colour is a Color"));
    }

    #[test]
    fn a_group_wraps_what_is_drawn_in_it() {
        let commands =
            draw("ui:group({ rotate = 30, alpha = 0.5, clip = true, offset = vector.create(10, 0), size = 40 }, function() ui:rect({ fill = color.hex('#ff0000') }) end)").unwrap();
        let [Command::Group { area, effect, commands }] = &commands[..] else { panic!("one group: {commands:?}") };
        assert_eq!(*area, Area { x: 10.0, y: 0.0, w: 40.0, h: 40.0 });
        assert_eq!(*effect, Effect { alpha: 0.5, rotate: 30.0, scale: 1.0, clip: true });
        assert_eq!(areas(commands), [(10.0, 0.0, 40.0, 40.0)], "its contents fill it, as in a stack");
    }

    #[test]
    fn group_mistakes_fail_loudly() {
        assert!(error("ui:group({ alpha = 2 }, function() end)").contains("between 0 and 1"));
        assert!(error("ui:group({ scale = 0 }, function() end)").contains("above 0"));
        assert!(error("ui:stack({ rotate = 10 }, function() end)").contains("unknown option rotate"));
    }

    #[test]
    fn path_mistakes_fail_loudly() {
        let square = "path.rect(vector.zero, 1)";
        assert!(error("ui:path(path.svg('M0 0 L'), { fill = color.hex('#ff0000') })").contains("isn't SVG path data"));
        assert!(error("ui:path('M0 0 L1 1', { fill = color.hex('#ff0000') })").contains("give it a path"));
        assert!(error(&format!("ui:path({square})")).contains("a fill, a stroke or both"));
        assert!(error(&format!("ui:path({square}, {{ fill = color.hex('#ff0000'), viewbox = {{ size = vector.create(0, 10) }} }})")).contains("above 0"));
        assert!(error(&format!("ui:path({square}, {{ fill = color.hex('#ff0000'), viewbox = {{ 0, 0, 24, 24 }} }})")).contains("unknown option 1"));
        assert!(error(&format!("ui:path({square}, {{ fill = color.hex('#ff0000'), viewbox = {{ offset = vector.one }} }})")).contains("give it a size"));
        assert!(error("path.new():line(vector.one)").contains("start with path:move"));
        assert!(error("path.new():move(1, 1)").contains("give it a vector"));
        assert!(error("path.polygon({ vector.zero, vector.one })").contains("three points or more"));
        assert!(error("path.polygon({ 0, 0, 1, 1, 2, 0 })").contains("give it a vector"));
        assert!(error("path.circle(vector.create(1e7, 0), 1)").contains("isn't within"));
    }
}
