import { useEffect } from "react";
import { create } from "zustand";
import { commands, type KeySetSummary, type Layer, type LayerItem, type LayerPriority, type LibraryError, type SetKey, type StackEntry, type Theme, type UnreadablePackage } from "./bindings";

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

/** The key sets, built-in ones first, read again each time a screen using them opens. */
export function useKeySets(): Listed<KeySetSummary> {
  useEffect(() => {
    void reloadKeySets();
  }, []);
  return useKeySetStore((s) => s.listed);
}

export function itemsOf<T>(listed: Listed<T>): T[] {
  return listed.state === "ready" ? listed.items : [];
}

/** Icon paths on a 24 px grid, as the mocks draw them. */
export const ICONS = {
  prev: "M18 6v12l-9-6z M7 6v12",
  play: "M8 5v14l11-7z",
  next: "M6 6v12l9-6z M17 6v12",
  micoff: "M15 10V6a3 3 0 0 0-5.9-.8 M9 9v2a3 3 0 0 0 5 2.2 M5 11a7 7 0 0 0 11.5 5.3 M19 11a7 7 0 0 1-.4 2.3 M12 18v3 M4 4l16 16",
  lock: "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z M8 11V8a4 4 0 0 1 8 0v3",
  dim: "M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6z M12 4v2 M12 18v2 M4 12h2 M18 12h2",
  bright: "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8z M12 2v3 M12 19v3 M2 12h3 M19 12h3 M5 5l2 2 M17 17l2 2 M5 19l2-2 M17 7l2-2",
  image: "M4 5h16v14H4z M4 16l5-5 4 4 3-3 4 4",
  moon: "M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z",
  send: "M4 12h13 M12 6l6 6-6 6",
  blank: "M5 5h14v14H5z",
} as const;

/** Built-in keys' icons, by set then key. A key set's own keys draw themselves on the keyboard, so they show their title here. */
const BUILT_IN_ICONS: Record<string, Record<string, string>> = {
  builtin: { image: ICONS.image, send: ICONS.send, blank: ICONS.blank, lock: ICONS.lock, dim: ICONS.dim, bright: ICONS.bright, sleep: ICONS.moon },
  "media-icons": { prev: ICONS.prev, play: ICONS.play, next: ICONS.next, mute: ICONS.micoff, "vol-down": ICONS.dim, "vol-up": ICONS.bright },
};

export function iconOf(set: string, key: string): string | null {
  return BUILT_IN_ICONS[set]?.[key] ?? null;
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

/** The key set packages `layers` use, built-in sets aside. */
export function layerKeySets(layers: Layer[]): string[] {
  return [...new Set(layers.flatMap((l) => Object.keys(l.sets)))].filter((set) => !(set in BUILT_IN_ICONS));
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

/** What a key shows: a built-in key's icon, or a key set's key as its set draws it. */
export type Face = { kind: "icon"; d: string } | { kind: "drawn"; src: string };

const stampOf = (set: KeySetSummary) => `${set.id}|${set.version}|${JSON.stringify(set.keys)}`;
const useFaceStore = create<{ drawn: Record<string, Record<string, string>> }>(() => ({ drawn: {} }));
const drawing = new Set<string>();
let keySize: Promise<{ w: number; h: number }> | null = null;

function panelKeySize() {
  keySize ??= commands.panelLayout().then((layout) => {
    const key = layout.keys[1] ?? layout.keys[0];
    return { w: key?.w ?? 64, h: key?.h ?? 64 };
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
  const wanted = sets.filter((s) => !s.built_in && !s.problem);
  const stamps = wanted.map(stampOf).join("\n");
  useEffect(() => {
    for (const set of wanted) void drawFaces(set);
  }, [stamps]);
  return (setId, key) => {
    const icon = iconOf(setId, key);
    if (icon) return { kind: "icon", d: icon };
    const set = sets.find((s) => s.id === setId);
    const src = set ? drawn[stampOf(set)]?.[key] : undefined;
    return src ? { kind: "drawn", src } : null;
  };
}

const BUILT_IN_WHAT: Record<string, Record<string, string>> = {
  builtin: {
    image: "Shows a picture; the key types as usual",
    send: "Shows a label and types a key you pick",
    blank: "Dark, and types nothing",
    lock: "Locks the PC (Win+L)",
    dim: "Screen brightness down",
    bright: "Screen brightness up",
    sleep: "Puts the PC to sleep",
  },
};

/** What pressing a key does, in a few words. */
export function whatKeyDoes(set: KeySetSummary, key: SetKey): string {
  if (set.built_in) return BUILT_IN_WHAT[set.id]?.[key.id] ?? "Icon only";
  return key.prevents_default ? "Replaces the key's own code" : "The key still types as usual";
}
