import { useEffect, useState } from "react";
import init, { placedKeys as placedKeysJson } from "./generated/glassdeck-preview/glassdeck_preview";
import type { StackEntry } from "./bindings";

let loading: Promise<unknown> | null = null;
let loaded = false;

/** crates/glassdeck-preview, loaded once. */
export function loadPreviewWasm(): Promise<unknown> {
  loading ??= init().then(() => {
    loaded = true;
  });
  return loading;
}

/** A key a layer placed: the layer, and the slot's name in its file */
export type PlacedAt = { layer: string; slot: string };
/** Which layer's key shows on each key, by the keyboard's own rules. Null is a key no layer places. */
export type PlacedKeys = (stack: StackEntry[], slots: Record<string, string[]>) => (PlacedAt | null)[];

const placedKeys: PlacedKeys = (stack, slots) => JSON.parse(placedKeysJson(JSON.stringify(stack), JSON.stringify(slots))) as (PlacedAt | null)[];

/** Null until the rules are loaded. */
export function usePlacedKeys(): PlacedKeys | null {
  const [ready, setReady] = useState(loaded);
  useEffect(() => {
    let live = true;
    void loadPreviewWasm().then(() => live && setReady(true));
    return () => {
      live = false;
    };
  }, []);
  return ready ? placedKeys : null;
}
