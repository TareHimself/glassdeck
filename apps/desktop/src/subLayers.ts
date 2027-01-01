import type { Layer, Placed, SubLayer, SubLayerKeys } from "./bindings";
import { keysLabel } from "./keyLayers";
import { t } from "./texts";

export type SubLayerType = SubLayerKeys["type"];
type Slots = Record<string, Placed>;

export const slotsOf = ({ keys }: SubLayer): Slots => (keys.type === "fixed" ? keys.slots : {});

export const keysOf = (subLayer: SubLayer): string => (subLayer.keys.type === "dynamic" ? t("common.dynamic") : keysLabel(Object.keys(slotsOf(subLayer)).length));

/** A script turns on a dynamic one once it has filled it, so only a fixed one starts on. */
export function newSubLayer(name: string, type: SubLayerType): SubLayer {
  return type === "fixed" ? { name, on_by_default: true, keys: { type, slots: {} } } : { name, on_by_default: false, keys: { type } };
}

function changed(layer: Layer, name: string, change: (subLayer: SubLayer) => SubLayer): Layer {
  return { ...layer, sub_layers: layer.sub_layers.map((s) => (s.name === name ? change(s) : s)) };
}

export const toggled = (layer: Layer, name: string): Layer => changed(layer, name, (s) => ({ ...s, on_by_default: !s.on_by_default }));

export const renamed = (layer: Layer, from: string, to: string): Layer => changed(layer, from, (s) => ({ ...s, name: to }));

/** The layer with `change` made to the keys of its sub-layer `name`. A dynamic one has none to change. */
export function withKeys(layer: Layer, name: string, change: (slots: Slots) => Slots): Layer {
  return changed(layer, name, (s) => (s.keys.type === "fixed" ? { ...s, keys: { type: "fixed", slots: change(s.keys.slots) } } : s));
}

/** The layer with `subLayer` at `at`, 0 being the top. */
export function inserted(layer: Layer, subLayer: SubLayer, at: number): Layer {
  return { ...layer, sub_layers: [...layer.sub_layers.slice(0, at), subLayer, ...layer.sub_layers.slice(at)] };
}

export const removed = (layer: Layer, name: string): Layer => ({ ...layer, sub_layers: layer.sub_layers.filter((s) => s.name !== name) });

/** The layer with its sub-layer `name` dropped just above or below the one called `over`. */
export function moved(layer: Layer, name: string, { over, after }: { over: string; after: boolean }): Layer {
  const moving = layer.sub_layers.find((s) => s.name === name);
  if (!moving || over === name) return layer;
  const rest = removed(layer, name);
  return inserted(rest, moving, rest.sub_layers.findIndex((s) => s.name === over) + (after ? 1 : 0));
}

/** The layer without the key set `setId` and every key placed from it. */
export function withoutSet(layer: Layer, setId: string): Layer {
  const { [setId]: _gone, ...sets } = layer.sets;
  const kept = layer.sub_layers.reduce((l, s) => withKeys(l, s.name, (slots) => Object.fromEntries(Object.entries(slots).filter(([, placed]) => placed.set !== setId))), layer);
  return { ...kept, sets };
}
