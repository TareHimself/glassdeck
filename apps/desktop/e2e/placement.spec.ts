import { expect, test } from "@playwright/test";
import { dragTo, freeSpot, guidesFor, nudged, slid, snapTargets, type Box, type Drag } from "../src/placement";

const AREA: Box = { x: 0, y: 0, w: 1920, h: 256 };
const KEYS_TOP = 336;
const MOVE: Drag = { kind: "move" };
const ANY = { min: { w: 8, h: 8 }, max: { w: 1920, h: 1080 } };
const NO_SNAP = 0;

test("a move near the widget area's edge snaps onto it, and the line shows", () => {
  const start = { x: 100, y: 100, w: 200, h: 100 };
  const targets = snapTargets(AREA, KEYS_TOP, []);
  const { box, guides } = dragTo(MOVE, start, start, -96, 0, ANY, [], targets, 6, false);
  expect(box).toEqual({ x: 0, y: 100, w: 200, h: 100 });
  expect(guides).toEqual([{ axis: "x", at: 0, from: 0, to: 1080 }]);
});

test("holding Alt moves freely, with no snapping and no lines", () => {
  const start = { x: 100, y: 100, w: 200, h: 100 };
  const { box, guides } = dragTo(MOVE, start, start, -88, 0, ANY, [], snapTargets(AREA, KEYS_TOP, []), 6, true);
  expect(box).toEqual({ x: 12, y: 100, w: 200, h: 100 });
  expect(guides).toEqual([]);
});

test("the area is only a guide: a widget goes past it, over the keys, but never off the panel", () => {
  const start = { x: 100, y: 100, w: 200, h: 100 };
  const targets = snapTargets(AREA, KEYS_TOP, []);
  expect(dragTo(MOVE, start, start, 0, 500, ANY, [], targets, NO_SNAP, false).box).toEqual({ x: 100, y: 600, w: 200, h: 100 });
  expect(dragTo(MOVE, start, start, 5000, 5000, ANY, [], targets, NO_SNAP, false).box).toEqual({ x: 1720, y: 980, w: 200, h: 100 });
});

test("a widget's centre snaps to another widget's centre, and the line spans both", () => {
  const other = { x: 600, y: 20, w: 200, h: 100 };
  const start = { x: 1000, y: 150, w: 100, h: 50 };
  const targets = snapTargets(AREA, KEYS_TOP, [other]);
  const { box, guides } = dragTo(MOVE, start, start, -347, 0, ANY, [other], targets, 6, false);
  expect(box.x + box.w / 2).toBe(700);
  expect(guides).toEqual([{ axis: "x", at: 700, from: 20, to: 200 }]);
});

test("dragging into another widget slides along its edge instead of stopping", () => {
  const other = { x: 400, y: 100, w: 200, h: 200 };
  const start = { x: 100, y: 150, w: 200, h: 100 };
  const { box } = dragTo(MOVE, start, start, 250, 40, ANY, [other], { x: [], y: [] }, NO_SNAP, false);
  expect(box).toEqual({ x: 200, y: 190, w: 200, h: 100 });
});

test("sliding takes whichever order lands nearer: up and past a widget's top", () => {
  const other = { x: 400, y: 100, w: 200, h: 200 };
  const from = { x: 200, y: 150, w: 200, h: 100 };
  expect(slid({ x: 300, y: 0, w: 200, h: 100 }, from, MOVE, [other])).toEqual({ x: 300, y: 0, w: 200, h: 100 });
  expect(slid({ x: 350, y: 140, w: 200, h: 100 }, from, MOVE, [other])).toEqual({ x: 200, y: 140, w: 200, h: 100 });
});

test("a resize stops at the widget it runs into, and only the dragged edge moves", () => {
  const other = { x: 400, y: 100, w: 200, h: 200 };
  const start = { x: 100, y: 150, w: 200, h: 100 };
  const resize: Drag = { kind: "resize", grip: "e" };
  const { box } = dragTo(resize, start, start, 300, 0, ANY, [other], { x: [], y: [] }, NO_SNAP, false);
  expect(box).toEqual({ x: 100, y: 150, w: 300, h: 100 });
});

test("a resize snaps only its dragged edge, and keeps the widget's bounds", () => {
  const start = { x: 100, y: 100, w: 200, h: 100 };
  const resize: Drag = { kind: "resize", grip: "w" };
  const targets = snapTargets(AREA, KEYS_TOP, []);
  expect(dragTo(resize, start, start, -96, 0, ANY, [], targets, 6, false).box).toEqual({ x: 0, y: 100, w: 300, h: 100 });
  const tight = { min: { w: 200, h: 100 }, max: { w: 250, h: 100 } };
  expect(dragTo(resize, start, start, -44, 0, tight, [], targets, 6, false).box).toEqual({ x: 56, y: 100, w: 244, h: 100 });
});

test("the area's bottom, Keyglass's divide above the keys, is a snap line", () => {
  const start = { x: 100, y: 100, w: 200, h: 100 };
  const { box, guides } = dragTo(MOVE, start, start, 0, 53, ANY, [], snapTargets(AREA, KEYS_TOP, []), 6, false);
  expect(box.y + box.h).toBe(256);
  expect(guides).toContainEqual({ axis: "y", at: 256, from: 0, to: 1920 });
});

test("the top of the keys is a snap line", () => {
  const start = { x: 100, y: 100, w: 200, h: 100 };
  const { box, guides } = dragTo(MOVE, start, start, 0, 133, ANY, [], snapTargets(AREA, KEYS_TOP, []), 6, false);
  expect(box.y + box.h).toBe(KEYS_TOP);
  expect(guides).toContainEqual({ axis: "y", at: KEYS_TOP, from: 0, to: 1920 });
});

test("guides show only for lines the widget sits on exactly", () => {
  const targets = snapTargets(AREA, KEYS_TOP, []);
  expect(guidesFor({ x: 9, y: 100, w: 200, h: 100 }, MOVE, targets)).toEqual([]);
});

test("arrow keys move 1 px at a time, slide along widgets, and stop at the panel's edge", () => {
  const other = { x: 400, y: 100, w: 200, h: 200 };
  expect(nudged({ x: 100, y: 100, w: 200, h: 100 }, 10, 0, [other])).toEqual({ x: 110, y: 100, w: 200, h: 100 });
  expect(nudged({ x: 195, y: 100, w: 200, h: 100 }, 10, 0, [other])).toEqual({ x: 200, y: 100, w: 200, h: 100 });
  expect(nudged({ x: 1715, y: 100, w: 200, h: 100 }, 10, 0, [])).toEqual({ x: 1720, y: 100, w: 200, h: 100 });
});

test("Add puts a widget in the widget area while there's room, then anywhere on the panel", () => {
  expect(freeSpot({ w: 320, h: 160 }, [], AREA)).toEqual({ x: 0, y: 0, w: 320, h: 160 });
  const full = [{ x: 0, y: 0, w: 1920, h: 300 }];
  expect(freeSpot({ w: 320, h: 160 }, full, AREA)).toEqual({ x: 0, y: 304, w: 320, h: 160 });
});
