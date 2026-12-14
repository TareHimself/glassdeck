import type { KeyTravel } from "./bindings";

export const TRACE_SAMPLES = 80;
/** Below this a key counts as let go, which ends a press. */
const AT_REST = 100;
/** The fill scale never shrinks below this, so a light touch doesn't look like a full press. */
export const MIN_SCALE = 1200;

export type KeyHistory = {
  /** The deepest travel of each read, oldest first. */
  trace: number[];
  /** The deepest travel of the press under way; 0 between presses. */
  pressPeak: number;
  lastPeak: number | null;
  highest: number;
};

export const NO_HISTORY: KeyHistory = { trace: Array<number>(TRACE_SAMPLES).fill(0), pressPeak: 0, lastPeak: null, highest: 0 };

/** `key.peak` is the deepest travel since the last read, so a quick press between reads still counts. */
export function nextHistory(before: KeyHistory, key: KeyTravel): KeyHistory {
  const trace = [...before.trace.slice(1 - TRACE_SAMPLES), key.peak];
  const highest = Math.max(before.highest, key.peak);
  const pressPeak = key.peak >= AT_REST ? Math.max(before.pressPeak, key.peak) : before.pressPeak;
  if (key.travel < AT_REST && pressPeak > 0) return { trace, pressPeak: 0, lastPeak: pressPeak, highest };
  return { trace, pressPeak, lastPeak: before.lastPeak, highest };
}

export function nextHistories(before: KeyHistory[], keys: KeyTravel[]): KeyHistory[] {
  return keys.map((key, i) => nextHistory(before[i] ?? NO_HISTORY, key));
}

export function scaleOf(histories: KeyHistory[]): number {
  return Math.max(MIN_SCALE, ...histories.map((h) => h.highest));
}

/** The trace as SVG polyline points in a `width` by `height` box, with `scale` at the top. */
export function tracePoints(trace: number[], scale: number, width: number, height: number): string {
  return trace.map((v, i) => `${((i * width) / (TRACE_SAMPLES - 1)).toFixed(1)},${heightOf(v, scale, height)}`).join(" ");
}

export function heightOf(value: number, scale: number, height: number): string {
  return (height - (Math.min(value, scale) / scale) * height).toFixed(1);
}
