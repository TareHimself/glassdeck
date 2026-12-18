import { useEffect, useRef } from "react";
import { create } from "zustand";
import { commands, type KeySetSummary, type Layer, type LayerItem, type LayerPriority, type LibraryError, type Placed, type SetKey, type StackEntry, type Theme, type UnreadablePackage } from "./bindings";

type Listed<T> = { state: "loading" } | { state: "ready"; items: T[]; unreadable: UnreadablePackage[] } | { state: "failed"; error: LibraryError };

const useLayerStore = create<{ listed: Listed<LayerItem> }>(() => ({ listed: { state: "loading" } }));
const useKeySetStore = create<{ listed: Listed<KeySetSummary> }>(() => ({ listed: { state: "loading" } }));

export async function reloadLayers(): Promise<LayerItem[]> {
  const result = await commands.listLayers();
  if (result.status === "error") {
    useLayerStore.setState({ listed: { state: "failed", error: result.error } });
    return [];
  }
  useLayerStore.setState({ listed: { state: "ready", items: result.data.layers, unreadable: result.data.unreadable } });
  return result.data.layers;
}

export async function reloadKeySets() {
  const result = await commands.listKeySets();
  useKeySetStore.setState({ listed: result.status === "ok" ? { state: "ready", items: result.data.sets, unreadable: result.data.unreadable } : { state: "failed", error: result.error } });
}

/** The library's layers, read again each time a screen using them opens. */
export function useLayers(): Listed<LayerItem> {
  useEffect(() => {
    void reloadLayers();
  }, []);
  return useLayerStore((s) => s.listed);
}

/** The library's key sets, read again each time a screen using them opens. */
export function useKeySets(): Listed<KeySetSummary> {
  useEffect(() => {
    void reloadKeySets();
  }, []);
  return useKeySetStore((s) => s.listed);
}

export function itemsOf<T>(listed: Listed<T>): T[] {
  return listed.state === "ready" ? listed.items : [];
}

/** What a placed key is, from its set's listing: null when the set or key isn't there. */
export function keyOf(sets: KeySetSummary[], set: string, key: string): { set: KeySetSummary; key: SetKey } | null {
  const found = sets.find((s) => s.id === set);
  const declared = found?.keys.find((k) => k.id === key);
  return found && declared ? { set: found, key: declared } : null;
}

export function keysLabel(n: number): string {
  return `${n} ${n === 1 ? "key" : "keys"}`;
}

export const PRIORITIES: { id: LayerPriority; name: string }[] = [
  { id: "high", name: "High" },
  { id: "normal", name: "Normal" },
  { id: "low", name: "Low" },
];

const RANK: Record<LayerPriority, number> = { high: 0, normal: 1, low: 2 };

export const priorityOf = (entry: StackEntry): LayerPriority => entry.priority ?? "normal";

/** The stack in the order the keyboard reads it: by priority, then as listed. */
export function ordered(stack: StackEntry[]): StackEntry[] {
  return stack
    .map((entry, i) => ({ entry, i }))
    .sort((a, b) => RANK[priorityOf(a.entry)] - RANK[priorityOf(b.entry)] || a.i - b.i)
    .map((x) => x.entry);
}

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

const APPLIED_LAYERS = "glassdeck.applied-layers";

/** Bumped when the applied layers are recorded, so the pages reading them draw again. */
const useAppliedLayersRecorded = create<{ times: number }>(() => ({ times: 0 }));

function layersOf(theme: Theme, items: LayerItem[]): string {
  const used = stackedLayers(theme).sort();
  return JSON.stringify(used.map((id) => [id, items.find((l) => l.id === id)?.layer ?? null]));
}

/** Called after an Apply that worked: the layers as they were sent. */
export async function rememberAppliedLayers(theme: Theme) {
  const applied = layersOf(theme, await reloadLayers());
  localStorage.setItem(APPLIED_LAYERS, applied);
  useAppliedLayersRecorded.setState(({ times }) => ({ times: times + 1 }));
}

/** Whether a layer the draft's stacks use was edited since the last Apply. */
export function useLayersEdited(draft: Theme | null): boolean {
  const listed = useLayerStore((s) => s.listed);
  useAppliedLayersRecorded((s) => s.times);
  if (!draft || listed.state !== "ready" || stackedLayers(draft).length === 0) return false;
  const applied = localStorage.getItem(APPLIED_LAYERS);
  return applied !== null && applied !== layersOf(draft, listed.items);
}

/** What the draft's layers add to an Apply: the key set packages they use, and whether a layer was edited since the last one. */
export function useDraftLayers(draft: Theme | null): { keySets: string[]; edited: boolean } {
  const listed = useLayers();
  const edited = useLayersEdited(draft);
  if (!draft) return { keySets: [], edited };
  const used = stackedLayers(draft).flatMap((id) => itemsOf(listed).find((l) => l.id === id)?.layer ?? []);
  return { keySets: layerKeySets(used), edited };
}

/** Router state that carries a layer being edited to the key set picker and back, so unsaved edits come back too. */
export type LayerDraft = { layer: Layer; editor: string; picked: string | null };

export function layerDraftOf(state: unknown): LayerDraft | null {
  if (typeof state !== "object" || state === null || !("layerDraft" in state)) return null;
  const draft: unknown = state.layerDraft;
  if (typeof draft !== "object" || draft === null || !("layer" in draft) || !("editor" in draft) || typeof draft.editor !== "string") return null;
  const layer: unknown = draft.layer;
  if (typeof layer !== "object" || layer === null || !("name" in layer) || typeof layer.name !== "string" || !("sets" in layer) || !("slots" in layer)) return null;
  const picked = "picked" in draft && typeof draft.picked === "string" ? draft.picked : null;
  return { layer: layer as Layer, editor: draft.editor, picked };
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

const stampOf = (set: KeySetSummary) => `${set.id}|${set.version}|${JSON.stringify(set.keys)}`;
const useFaceStore = create<{ drawn: Record<string, Record<string, string>> }>(() => ({ drawn: {} }));
const drawing = new Set<string>();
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
  drawing.add(stamp);
  const { w, h } = await panelKeySize();
  const result = await commands.drawSetKeys(set.id, w, h);
  drawing.delete(stamp);
  if (result.status === "error") return console.error(`drawing ${set.id}'s keys`, result.error);
  useFaceStore.setState((s) => ({ drawn: { ...s.drawn, [stamp]: Object.fromEntries(result.data.map((k) => [k.key, k.face])) } }));
}

/** Drops the drawn faces of `id`, after its script changed. */
export function forgetFaces(id: string) {
  useFaceStore.setState((s) => ({ drawn: Object.fromEntries(Object.entries(s.drawn).filter(([stamp]) => !stamp.startsWith(`${id}|`))) }));
}

/** Each key's face in `sets`, drawing the sets' keys the first time they're asked for. */
export function useFaces(sets: KeySetSummary[]): (set: string, key: string) => Face | null {
  const drawn = useFaceStore((s) => s.drawn);
  const wanted = sets.filter((s) => !s.problem);
  const stamps = wanted.map(stampOf).join("\n");
  useEffect(() => {
    for (const set of wanted) void drawFaces(set);
  }, [stamps]);
  return (setId, key) => {
    const set = sets.find((s) => s.id === setId);
    const src = set ? drawn[stampOf(set)]?.[key] : undefined;
    return src ? { src } : null;
  };
}

/** Waits out a drag on a colour or a burst of typing before drawing. */
const REDRAW_MS = 120;

type PlacedKey = { slot: string; stamp: string; set: KeySetSummary; setOptions: Layer["sets"][string]; placed: Placed };

/** The layers' keys that draw differently from their set's own look, because options are set for them. */
function placedWithOptions(sets: KeySetSummary[], layers: Layer[]): PlacedKey[] {
  return layers.flatMap((layer, n) =>
    Object.entries(layer.slots).flatMap(([slot, placed]) => {
      const set = sets.find((s) => s.id === placed.set && !s.problem);
      const setOptions = layer.sets[placed.set] ?? {};
      if (!set || Object.keys(setOptions).length + Object.keys(placed.options).length === 0) return [];
      return [{ slot: `${n}|${slot}|${placed.set}|${placed.key}`, stamp: `${stampOf(set)}|${placed.key}|${JSON.stringify([placed.options, setOptions])}`, set, setOptions, placed }];
    }),
  );
}

async function drawPlaced({ stamp, set, setOptions, placed }: PlacedKey) {
  if (drawing.has(stamp) || useFaceStore.getState().drawn[stamp]) return;
  drawing.add(stamp);
  const { w, h } = await panelKeySize();
  const result = await commands.drawPlacedKey(set.id, placed.key, placed.options, setOptions, w, h);
  drawing.delete(stamp);
  if (result.status === "error") return console.error(`drawing ${set.id}'s ${placed.key}`, result.error);
  useFaceStore.setState((s) => ({ drawn: { ...s.drawn, [stamp]: { [placed.key]: result.data } } }));
}

/** The face of the key in a slot of the `n`th layer, drawn with its options. A changed key keeps its last face until the new one is drawn. */
export function usePlacedFaces(sets: KeySetSummary[], layers: Layer[]): (n: number, slot: string) => Face | null {
  const faceOf = useFaces(sets);
  const drawn = useFaceStore((s) => s.drawn);
  const last = useRef(new Map<string, string>());
  const wanted = placedWithOptions(sets, layers);
  const stamps = wanted.map((k) => k.stamp).join("\n");
  useEffect(() => {
    const timer = setTimeout(() => wanted.forEach((key) => void drawPlaced(key)), REDRAW_MS);
    return () => clearTimeout(timer);
  }, [stamps]);
  useEffect(() => {
    for (const { slot, stamp, placed } of wanted) {
      const src = drawn[stamp]?.[placed.key];
      if (src) last.current.set(slot, src);
    }
  }, [stamps, drawn]);
  return (n, slot) => {
    const placed = layers[n]?.slots[slot];
    if (!placed) return null;
    const id = `${n}|${slot}|${placed.set}|${placed.key}`;
    const own = wanted.find((k) => k.slot === id);
    const src = own && (drawn[own.stamp]?.[placed.key] ?? last.current.get(id));
    return src ? { src } : faceOf(placed.set, placed.key);
  };
}

/** What pressing a key does, in a few words. */
export function whatKeyDoes(key: SetKey): string {
  return key.prevents_default ? "Replaces the key's own code" : "The key still types as usual";
}
