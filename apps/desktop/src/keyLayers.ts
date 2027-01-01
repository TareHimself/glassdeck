import { useEffect, useRef } from "react";
import { create } from "zustand";
import type { Listed } from "./library";
import { importsOf, useImportCount } from "./imports";
import { commands, type KeySetSummary, type Layer, type LayerItem, type LayerPriority, type OnKey, type Placed, type SetKey, type StackEntry, type Theme, type UnreadablePackage, type Value } from "./bindings";
import { t } from "./texts";

type Library<T> = Listed<{ items: T[]; unreadable: UnreadablePackage[] }>;

const useLayerStore = create<{ listed: Library<LayerItem> }>(() => ({ listed: { state: "loading" } }));
const useKeySetStore = create<{ listed: Library<KeySetSummary> }>(() => ({ listed: { state: "loading" } }));

export async function reloadLayers() {
  const result = await commands.listLayers();
  useLayerStore.setState({ listed: result.status === "ok" ? { state: "ready", items: result.data.layers, unreadable: result.data.unreadable } : { state: "failed", error: result.error } });
}

async function reloadKeySets() {
  const result = await commands.listKeySets();
  useKeySetStore.setState({ listed: result.status === "ok" ? { state: "ready", items: result.data.sets, unreadable: result.data.unreadable } : { state: "failed", error: result.error } });
}

/** The library's layers, read again each time a screen using them opens, and after an import. */
export function useLayers(): Library<LayerItem> {
  const imports = useImportCount();
  useEffect(() => {
    void reloadLayers();
  }, [imports]);
  return useLayerStore((s) => s.listed);
}

/** The library's key sets, read again each time a screen using them opens, and after an import. */
export function useKeySets(): Library<KeySetSummary> {
  const imports = useImportCount();
  useEffect(() => {
    void reloadKeySets();
  }, [imports]);
  return useKeySetStore((s) => s.listed);
}

export function itemsOf<T>(listed: Listed<{ items: T[] }>): T[] {
  return listed.state === "ready" ? listed.items : [];
}

/** The layers `theme` uses that the library can't open. */
export function unreadableLayers(theme: Theme, listed: Library<LayerItem>): UnreadablePackage[] {
  const stacked = stackedLayers(theme);
  return listed.state === "ready" ? listed.unreadable.filter((layer) => stacked.includes(layer.id)) : [];
}

/** What a placed key is, from its set's listing: null when the set or key isn't there. */
export function keyOf(sets: KeySetSummary[], set: string, key: string): { set: KeySetSummary; key: SetKey } | null {
  const found = sets.find((s) => s.id === set);
  const declared = found?.keys.find((k) => k.id === key);
  return found && declared ? { set: found, key: declared } : null;
}

export const setTitle = (sets: KeySetSummary[], id: string): string => sets.find((s) => s.id === id)?.title ?? id;

/** `key` of `set` as a layer places it: a designed key only changes the look, so it takes no options. */
export function placedOf(set: string, key: SetKey): Placed {
  return key.design ? { type: "visual", set, id: key.id } : { type: "action", set, id: key.id, options: {} };
}

export const optionsOf = (placed: Placed): Record<string, Value> => (placed.type === "action" ? placed.options : {});

export const keysLabel = (count: number): string => t("keyLayers.keys", { count });

export const PRIORITIES: { id: LayerPriority; name: string }[] = [
  { id: "high", name: t("keyLayers.high") },
  { id: "normal", name: t("keyLayers.normal") },
  { id: "low", name: t("keyLayers.low") },
];

export const priorityOf = (entry: StackEntry): LayerPriority => entry.priority ?? "normal";

/** Where a dragged layer would land: before or after a row, or at the end of a priority group. */
export type DropTarget = { over: string | null; priority: LayerPriority; after: boolean };

/** The stack with `id` moved to `target`, taking the target's priority. */
export function dropped(stack: StackEntry[], id: string, target: DropTarget): StackEntry[] {
  const moving = stack.find((e) => e.layer === id);
  if (!moving || target.over === id) return stack;
  const rest = stack.filter((e) => e.layer !== id);
  const rank = PRIORITIES.findIndex((p) => p.id === target.priority);
  let at: number;
  if (target.over) {
    at = rest.findIndex((e) => e.layer === target.over) + (target.after ? 1 : 0);
  } else {
    const last = rest.map(priorityOf).lastIndexOf(target.priority);
    at = last === -1 ? rest.filter((e) => PRIORITIES.findIndex((p) => p.id === priorityOf(e)) < rank).length : last + 1;
  }
  rest.splice(at, 0, { ...moving, priority: target.priority });
  return rest;
}

/** Every layer either stack of `theme` uses. */
export function stackedLayers(theme: Theme): string[] {
  return [...new Set([...(theme.stacks?.base ?? []), ...(theme.stacks?.fn ?? [])].map((e) => e.layer))];
}

/** The key set packages `layers` use. */
export function layerKeySets(layers: Layer[]): string[] {
  return [...new Set(layers.flatMap((l) => Object.keys(l.sets)))];
}

/**
 * Router state that carries a layer being edited to the key set picker and back, so unsaved edits come back too.
 * `opened` is what the edits started from, null for a new layer.
 */
export type LayerDraft = { layer: Layer; editor: string; subLayer: string | null; picked: string | null; opened: OpenedLayer | null };

/** A layer as it was last read or saved, by the revision a save has to find on disk still. */
export type OpenedLayer = { title: string; text: string; revision: string };

function openedLayerOf(draft: object): OpenedLayer | null {
  const opened: unknown = "opened" in draft ? draft.opened : null;
  if (typeof opened !== "object" || opened === null || !("title" in opened) || !("text" in opened) || !("revision" in opened)) return null;
  const { title, text, revision } = opened;
  return typeof title === "string" && typeof text === "string" && typeof revision === "string" ? { title, text, revision } : null;
}

export function layerDraftOf(state: unknown): LayerDraft | null {
  if (typeof state !== "object" || state === null || !("layerDraft" in state)) return null;
  const draft: unknown = state.layerDraft;
  if (typeof draft !== "object" || draft === null || !("layer" in draft) || !("editor" in draft) || typeof draft.editor !== "string") return null;
  const layer: unknown = draft.layer;
  if (typeof layer !== "object" || layer === null || !("title" in layer) || typeof layer.title !== "string" || !("sets" in layer) || !("sub_layers" in layer) || !("keyboard_script" in layer)) return null;
  const picked = "picked" in draft && typeof draft.picked === "string" ? draft.picked : null;
  const subLayer = "subLayer" in draft && typeof draft.subLayer === "string" ? draft.subLayer : null;
  return { layer: layer as Layer, editor: draft.editor, subLayer, picked, opened: openedLayerOf(draft) };
}

export function withLayerDraft(state: unknown, draft: LayerDraft): Record<string, unknown> {
  const rest = typeof state === "object" && state !== null ? state : {};
  return { ...rest, layerDraft: draft };
}

export function withoutDraft(state: unknown): Record<string, unknown> {
  if (typeof state !== "object" || state === null) return {};
  const { layerDraft: _gone, ...rest } = state as Record<string, unknown>;
  return rest;
}

/** What a key shows: the key as its set draws it. */
export type Face = { src: string };

const stampOf = (set: KeySetSummary) => `${set.id}|${set.version}|${importsOf(set.id)}|${JSON.stringify(set.keys)}`;
type Faces = Record<string, string>;
/** The faces drawn for each stamp, and each set's last ones, shown until it's drawn again. */
const useFaceStore = create<{ drawn: Record<string, Faces>; last: Record<string, Faces> }>(() => ({ drawn: {}, last: {} }));
const drawing = new Map<string, symbol>();
let keySize: Promise<{ w: number; h: number }> | null = null;

/** A panel key's size in whole pixels, the size keys are drawn at. */
export function panelKeySize() {
  keySize ??= commands.panelLayout().then((layout) => {
    const key = layout.keys[1] ?? layout.keys[0];
    return { w: Math.round(key?.w ?? 64), h: Math.round(key?.h ?? 64) };
  });
  return keySize;
}

async function drawFaces(set: KeySetSummary) {
  const stamp = stampOf(set);
  if (drawing.has(stamp) || useFaceStore.getState().drawn[stamp]) return;
  const run = Symbol(stamp);
  drawing.set(stamp, run);
  const { w, h } = await panelKeySize();
  const result = await commands.drawSetKeys(set.id, w, h);
  if (drawing.get(stamp) !== run) return;
  drawing.delete(stamp);
  if (result.status === "error") return console.error(`drawing ${set.id}'s keys`, result.error);
  const faces = Object.fromEntries(result.data.map((k) => [k.key, k.face]));
  useFaceStore.setState((s) => ({ drawn: { ...s.drawn, [stamp]: faces }, last: { ...s.last, [set.id]: faces } }));
}

/** Has the set's keys drawn again, also the ones on layers, after its scripts changed. */
export function forgetFaces(setId: string) {
  const isOfSet = (stamp: string) => stamp.startsWith(`${setId}|`);
  for (const stamp of [...drawing.keys()].filter(isOfSet)) drawing.delete(stamp);
  useFaceStore.setState(({ drawn }) => ({ drawn: Object.fromEntries(Object.entries(drawn).filter(([stamp]) => !isOfSet(stamp))) }));
}

/** Each key's face in `sets`, drawing the sets' keys the first time they're asked for. */
export function useFaces(sets: KeySetSummary[]): (set: string, key: string) => Face | null {
  const { drawn, last } = useFaceStore();
  const wanted = sets.filter((s) => !s.problem);
  const undrawn = wanted.map(stampOf).filter((stamp) => !drawn[stamp]).join("\n");
  useEffect(() => {
    for (const set of wanted) void drawFaces(set);
  }, [undrawn]);
  return (setId, key) => {
    const set = sets.find((s) => s.id === setId);
    const src = set ? (drawn[stampOf(set)] ?? last[set.id])?.[key] : undefined;
    return src ? { src } : null;
  };
}

/** Waits out a drag on a colour or a burst of typing before drawing. */
const REDRAW_MS = 120;

/** The keys to draw at once, by the key each is on, with the options of the sets they are from. */
export type KeysOnLayer = { sets: Layer["sets"]; slots: Record<string, Placed> };

type PlacedKey = { slot: string; stamp: string; set: KeySetSummary; setOptions: Layer["sets"][string]; placed: Placed; on: OnKey };

/** What is on a layer's keys while only its sub-layers that are on by default are on. */
export const shownKeys = (item: LayerItem): KeysOnLayer => ({ sets: item.layer.sets, slots: item.shown });

/** The layers' actions. Each draws by itself, because it can look different by its options, its key and that key's label. */
function placedActions(sets: KeySetSummary[], layers: KeysOnLayer[], withFn: boolean): PlacedKey[] {
  return layers.flatMap((layer, n) =>
    Object.entries(layer.slots).flatMap(([slot, placed]) => {
      const set = sets.find((s) => s.id === placed.set && !s.problem);
      if (!set || placed.type !== "action") return [];
      const setOptions = layer.sets[placed.set] ?? {};
      const on = { id: slot, with_fn: withFn };
      return [{ slot: `${n}|${slot}|${placed.set}|${placed.id}`, stamp: `${stampOf(set)}|${placed.id}|${JSON.stringify([on, placed.options, setOptions])}`, set, setOptions, placed, on }];
    }),
  );
}

async function drawPlaced({ stamp, set, setOptions, placed, on }: PlacedKey) {
  if (drawing.has(stamp) || useFaceStore.getState().drawn[stamp]) return;
  const run = Symbol(stamp);
  drawing.set(stamp, run);
  const { w, h } = await panelKeySize();
  const result = await commands.drawPlacedKey(on, placed, setOptions, w, h);
  if (drawing.get(stamp) !== run) return;
  drawing.delete(stamp);
  if (result.status === "error") return console.error(`drawing ${set.id}'s ${placed.id}`, result.error);
  useFaceStore.setState((s) => ({ drawn: { ...s.drawn, [stamp]: { [placed.id]: result.data } } }));
}

/** The face of the key in a slot of the `n`th layer, drawn with its options and on its key, `withFn` or not. A changed key keeps its last face until the new one is drawn. */
export function usePlacedFaces(sets: KeySetSummary[], layers: KeysOnLayer[], withFn = false): (n: number, slot: string) => Face | null {
  const faceOf = useFaces(sets);
  const drawn = useFaceStore((s) => s.drawn);
  const last = useRef(new Map<string, string>());
  const wanted = placedActions(sets, layers, withFn);
  const stamps = wanted.map((k) => k.stamp).join("\n");
  useEffect(() => {
    const timer = setTimeout(() => wanted.forEach((key) => void drawPlaced(key)), REDRAW_MS);
    return () => clearTimeout(timer);
  }, [stamps]);
  useEffect(() => {
    for (const { slot, stamp, placed } of wanted) {
      const src = drawn[stamp]?.[placed.id];
      if (src) last.current.set(slot, src);
    }
  }, [stamps, drawn]);
  return (n, slot) => {
    const placed = layers[n]?.slots[slot];
    if (!placed) return null;
    const id = `${n}|${slot}|${placed.set}|${placed.id}`;
    const own = wanted.find((k) => k.slot === id);
    const src = own && (drawn[own.stamp]?.[placed.id] ?? last.current.get(id));
    return src ? { src } : faceOf(placed.set, placed.id);
  };
}

/** What pressing a key does, in a few words. */
export function whatKeyDoes(key: SetKey): string {
  return key.prevents_default ? t("keyLayers.replacesKeyCode") : t("keyLayers.keyStillTypes");
}
