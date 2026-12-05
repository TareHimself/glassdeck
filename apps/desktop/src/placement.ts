import { PANEL_SIZE } from "./bindings";

/** A rectangle on the panel, in panel pixels. */
export type Box = { x: number; y: number; w: number; h: number };
type Size = { w: number; h: number };

/** A handle on the selected widget: a corner or the middle of an edge, by compass point. */
export type Grip = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
type Side = -1 | 0 | 1;

/** Which edge each grip drags on each axis: -1 the left or top, 1 the right or bottom, 0 neither. */
export const GRIP_SIDES: Record<Grip, { x: Side; y: Side }> = {
  nw: { x: -1, y: -1 },
  n: { x: 0, y: -1 },
  ne: { x: 1, y: -1 },
  e: { x: 1, y: 0 },
  se: { x: 1, y: 1 },
  s: { x: 0, y: 1 },
  sw: { x: -1, y: 1 },
  w: { x: -1, y: 0 },
};

export type Drag = { kind: "move" } | { kind: "resize"; grip: Grip };

type Axis = "x" | "y";
const AXES: Record<Axis, { at: "x" | "y"; length: "w" | "h"; across: Axis }> = {
  x: { at: "x", length: "w", across: "y" },
  y: { at: "y", length: "h", across: "x" },
};

/** A line a dragged edge or centre snaps to; `of` is the widget it belongs to, or null for the panel, the area and the keys. */
export type Target = { at: number; of: Box | null };
export type Targets = Record<Axis, Target[]>;

/** A snap line to draw: a vertical one at x = `at` when `axis` is "x", spanning `from` to `to` across. */
export type Guide = { axis: Axis; at: number; from: number; to: number };

const whole = Math.round;
const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));

export function overlaps(a: Box, b: Box): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

/** How far apart Add looks for room: a search step, not a grid widgets must sit on. */
const SEARCH_STEP = 8;

/** The first spot, top row first, where a widget of `size` fits without overlapping `taken`: inside `area` if it can, else anywhere on the panel. */
export function freeSpot(size: Size, taken: Box[], area: Box): Box | null {
  const within = (room: Box) => {
    for (let y = room.y; y + size.h <= room.y + room.h; y += SEARCH_STEP) {
      for (let x = room.x; x + size.w <= room.x + room.w; x += SEARCH_STEP) {
        const box = { x, y, ...size };
        if (!taken.some((t) => overlaps(box, t))) return box;
      }
    }
    return null;
  };
  return within(area) ?? within({ x: 0, y: 0, ...PANEL_SIZE });
}

/** The widget area on whole pixels, as snapping and Add use it. */
export function wholeArea(area: { x: number | null; y: number | null; w: number | null; h: number | null }): Box {
  const x = whole(area.x ?? 0);
  const y = whole(area.y ?? 0);
  return { x, y, w: whole((area.x ?? 0) + (area.w ?? 0)) - x, h: whole((area.y ?? 0) + (area.h ?? 0)) - y };
}

/** Every line a widget snaps to: the panel's edges, the widget area's, the top of the keys, and the other widgets' edges and centres. */
export function snapTargets(area: Box, keysTop: number, others: Box[]): Targets {
  const fixed = (lines: number[]): Target[] => lines.map((at) => ({ at, of: null }));
  const ofWidgets = (axis: Axis): Target[] => {
    const { at, length } = AXES[axis];
    return others.flatMap((o) => [o[at], o[at] + o[length] / 2, o[at] + o[length]].map((line) => ({ at: line, of: o })));
  };
  return {
    x: [...fixed([0, PANEL_SIZE.w, area.x, area.x + area.w]), ...ofWidgets("x")],
    y: [...fixed([0, PANEL_SIZE.h, area.y, area.y + area.h, keysTop]), ...ofWidgets("y")],
  };
}

/** One axis of a resize: the dragged edge moves by delta and the other stays put, within the length bounds and the panel. */
function resizedSpan(start: number, length: number, delta: number, side: Side, min: number, max: number, room: number): [number, number] {
  if (side === 1) return [start, clamp(whole(length + delta), min, Math.min(max, room - start))];
  if (side === -1) {
    const end = start + length;
    const next = clamp(whole(length - delta), min, Math.min(max, end));
    return [end - next, next];
  }
  return [start, length];
}

/** Where a move or resize by (dx, dy) panel pixels lands, before snapping: on a whole pixel, on the panel and inside the widget's bounds. */
export function dragged(start: Box, drag: Drag, dx: number, dy: number, bounds: { min: Size; max: Size }): Box {
  if (drag.kind === "move") {
    return { ...start, x: clamp(whole(start.x + dx), 0, PANEL_SIZE.w - start.w), y: clamp(whole(start.y + dy), 0, PANEL_SIZE.h - start.h) };
  }
  const sides = GRIP_SIDES[drag.grip];
  const [x, w] = resizedSpan(start.x, start.w, dx, sides.x, bounds.min.w, bounds.max.w, PANEL_SIZE.w);
  const [y, h] = resizedSpan(start.y, start.h, dy, sides.y, bounds.min.h, bounds.max.h, PANEL_SIZE.h);
  return { ...start, x, y, w, h };
}

/** The positions on one axis that a drag carries along: the whole box's edges and centre, or one edge, or none. */
function carried(box: Box, drag: Drag, axis: Axis): number[] {
  const { at, length } = AXES[axis];
  if (drag.kind === "move") return [box[at], box[at] + box[length] / 2, box[at] + box[length]];
  const side = GRIP_SIDES[drag.grip][axis];
  if (side === 0) return [];
  return [side === 1 ? box[at] + box[length] : box[at]];
}

/** The box with each axis's nearest carried position pulled onto a target within `threshold`; resizes keep the widget's bounds. */
export function snapped(box: Box, drag: Drag, targets: Targets, threshold: number, bounds: { min: Size; max: Size }): Box {
  let next = box;
  for (const axis of ["x", "y"] as const) {
    let best: { from: number; to: number } | null = null;
    for (const from of carried(next, drag, axis)) {
      for (const { at: to } of targets[axis]) {
        if (Math.abs(to - from) <= threshold && (!best || Math.abs(to - from) < Math.abs(best.to - best.from))) best = { from, to };
      }
    }
    if (!best) continue;
    const { at, length } = AXES[axis];
    const shift = whole(best.to - best.from);
    if (drag.kind === "move") {
      next = { ...next, [at]: clamp(next[at] + shift, 0, PANEL_SIZE[length] - next[length]) };
      continue;
    }
    const side = GRIP_SIDES[drag.grip][axis];
    const grown = side === 1 ? next[length] + shift : next[length] - shift;
    if (grown < bounds.min[length] || grown > bounds.max[length]) continue;
    next = side === 1 ? { ...next, [length]: grown } : { ...next, [at]: next[at] + shift, [length]: grown };
  }
  return next;
}

/** How far `box` can go by `delta` along `axis` before its leading edge meets a widget in its way. */
function reach(box: Box, axis: Axis, delta: number, others: Box[]): number {
  const { at, length, across } = AXES[axis];
  const acrossLength = AXES[across].length;
  let allowed = delta;
  for (const o of others) {
    if (!(box[across] < o[across] + o[acrossLength] && o[across] < box[across] + box[acrossLength])) continue;
    if (delta > 0 && o[at] >= box[at] + box[length]) allowed = Math.min(allowed, o[at] - (box[at] + box[length]));
    if (delta < 0 && o[at] + o[length] <= box[at]) allowed = Math.max(allowed, o[at] + o[length] - box[at]);
  }
  return allowed;
}

/** `box` stepped toward `want` along one axis, stopping where it meets another widget. */
function stepped(box: Box, want: Box, drag: Drag, axis: Axis, others: Box[]): Box {
  const { at, length } = AXES[axis];
  if (drag.kind === "move") return { ...box, [at]: box[at] + reach(box, axis, want[at] - box[at], others) };
  const side = GRIP_SIDES[drag.grip][axis];
  if (side === 1) {
    const delta = want[at] + want[length] - (box[at] + box[length]);
    return { ...box, [length]: box[length] + (delta > 0 ? reach(box, axis, delta, others) : delta) };
  }
  if (side === -1) {
    const delta = want[at] - box[at];
    const moved = delta < 0 ? reach(box, axis, delta, others) : delta;
    return { ...box, [at]: box[at] + moved, [length]: box[length] - moved };
  }
  return box;
}

const distance = (a: Box, b: Box) => Math.abs(a.x - b.x) + Math.abs(a.y - b.y) + Math.abs(a.w - b.w) + Math.abs(a.h - b.h);

/** Widgets don't overlap: a drag that would run into one slides along it instead, from `from`, the last place that was clear. */
export function slid(want: Box, from: Box, drag: Drag, others: Box[]): Box {
  if (!others.some((o) => overlaps(want, o))) return want;
  const xFirst = stepped(stepped(from, want, drag, "x", others), want, drag, "y", others);
  const yFirst = stepped(stepped(from, want, drag, "y", others), want, drag, "x", others);
  return distance(xFirst, want) <= distance(yFirst, want) ? xFirst : yFirst;
}

/** The snap lines `box`'s carried positions sit on exactly, to draw while dragging. */
export function guidesFor(box: Box, drag: Drag, targets: Targets): Guide[] {
  const guides: Guide[] = [];
  for (const axis of ["x", "y"] as const) {
    const { across } = AXES[axis];
    const { at: acrossAt, length: acrossLength } = AXES[across];
    for (const position of carried(box, drag, axis)) {
      for (const target of targets[axis]) {
        if (Math.abs(target.at - position) >= 0.5 || guides.some((g) => g.axis === axis && g.at === target.at)) continue;
        const span = target.of
          ? [Math.min(box[acrossAt], target.of[acrossAt]), Math.max(box[acrossAt] + box[acrossLength], target.of[acrossAt] + target.of[acrossLength])]
          : [0, PANEL_SIZE[acrossLength]];
        guides.push({ axis, at: target.at, from: span[0]!, to: span[1]! });
      }
    }
  }
  return guides;
}

/** Where a drag by (dx, dy) panel pixels puts the widget, and the snap lines to show: snapped unless `free`, sliding along other widgets. */
export function dragTo(drag: Drag, start: Box, last: Box, dx: number, dy: number, bounds: { min: Size; max: Size }, others: Box[], targets: Targets, threshold: number, free: boolean): { box: Box; guides: Guide[] } {
  const raw = dragged(start, drag, dx, dy, bounds);
  const box = slid(free ? raw : snapped(raw, drag, targets, threshold, bounds), last, drag, others);
  return { box, guides: free ? [] : guidesFor(box, drag, targets) };
}

/** The widget moved by (dx, dy) by the arrow keys: on the panel, sliding along other widgets. */
export function nudged(box: Box, dx: number, dy: number, others: Box[]): Box {
  const want = { ...box, x: clamp(box.x + dx, 0, PANEL_SIZE.w - box.w), y: clamp(box.y + dy, 0, PANEL_SIZE.h - box.h) };
  return slid(want, box, { kind: "move" }, others);
}
