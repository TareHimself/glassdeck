import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import {
  BUILT_IN_EFFECT,
  commands,
  EFFECT_SCALE,
  events,
  type EffectPicture,
  type EffectSummary,
  type LibraryError,
  type PanelRect,
  type PreviewedEffect,
  type Program,
  type ScriptError,
  type UnreadablePackage,
} from "./bindings";
import { Latest } from "./latest";
import { describeLibraryError } from "./library";
import { nextPreviewRun } from "./previews";

export const RING_TITLE = "Ring";
/** The keys the effect strips show, in this order */
const STRIP_LABELS = ["H", "J", "K", "L"];
/** The key a still shows a press of */
export const STILL_LABEL = "J";

/** A key effect to choose: the built-in ring, or one of the library's scripts. */
export type EffectChoice = { kind: "built_in" } | { kind: "script"; effect: EffectSummary };

export const RING: EffectChoice = { kind: "built_in" };

export function choiceId(choice: EffectChoice): string {
  return choice.kind === "built_in" ? BUILT_IN_EFFECT : choice.effect.id;
}

export function choiceTitle(choice: EffectChoice): string {
  return choice.kind === "built_in" ? RING_TITLE : choice.effect.title;
}

/** The effect a theme names, drawn as the library has it. */
export function previewedOf(id: string): PreviewedEffect {
  return id === BUILT_IN_EFFECT ? { kind: "built_in" } : { kind: "saved", id };
}

type Library = { state: "loading" } | { state: "ready"; effects: EffectSummary[]; unreadable: UnreadablePackage[] } | { state: "failed"; error: LibraryError };

export function useEffects() {
  const [library, setLibrary] = useState<Library>({ state: "loading" });
  const reload = async () => {
    const result = await commands.listEffects();
    setLibrary(result.status === "ok" ? { state: "ready", ...result.data } : { state: "failed", error: result.error });
  };
  useEffect(() => {
    void reload();
  }, []);
  return { library, reload };
}

/** A box on the effect layer, in its pixels. */
export type LayerRect = { x: number; y: number; w: number; h: number };

/** A key on the effect layer: `index` in the layout's order. */
export type LayerKey = { index: number; label: string; rect: LayerRect };

let layoutKeys: Promise<LayerKey[]> | null = null;

function onLayer(rect: PanelRect): LayerRect {
  return { x: (rect.x ?? 0) * EFFECT_SCALE, y: (rect.y ?? 0) * EFFECT_SCALE, w: (rect.w ?? 0) * EFFECT_SCALE, h: (rect.h ?? 0) * EFFECT_SCALE };
}

/** H, J, K and L, where the effect layer has them. */
export function useStripKeys(): LayerKey[] | null {
  const [keys, setKeys] = useState<LayerKey[] | null>(null);
  useEffect(() => {
    layoutKeys ??= commands.panelLayout().then((layout) =>
      STRIP_LABELS.flatMap((label) => {
        const index = layout.labels.indexOf(label);
        const rect = layout.keys[index];
        return rect ? [{ index, label, rect: onLayer(rect) }] : [];
      }),
    );
    let alive = true;
    void layoutKeys.then((found) => alive && setKeys(found));
    return () => {
      alive = false;
    };
  }, []);
  return keys;
}

export type EffectStill = { state: "loading" } | { state: "ready"; picture: EffectPicture | null } | { state: "failed"; reason: string };

const useStills = create<{ [id: string]: EffectStill | undefined }>(() => ({}));

function stillOf(result: Awaited<ReturnType<typeof commands.effectStill>>): EffectStill {
  if (result.status === "ok") return { state: "ready", picture: result.data };
  const error = result.error;
  return { state: "failed", reason: error.kind === "library" ? describeLibraryError(error.error) : error.error.message };
}

/** A press of J drawn by the effect `id`, asked for once until `forgetEffectStill`. */
export function useEffectStill(id: string): EffectStill {
  const still = useStills((s) => s[id]);
  useEffect(() => {
    if (still) return;
    useStills.setState({ [id]: { state: "loading" } });
    void commands.effectStill(previewedOf(id)).then((result) => useStills.setState({ [id]: stillOf(result) }));
  }, [id, still]);
  return still ?? { state: "loading" };
}

/** What a new effect of `program` draws, as the New effect dialog shows it. */
export function useStartingStill(program: Program): EffectStill {
  const [still, setStill] = useState<EffectStill>({ state: "loading" });
  useEffect(() => {
    let current = true;
    setStill({ state: "loading" });
    void commands.effectStill({ kind: "starting", program }).then((result) => current && setStill(stillOf(result)));
    return () => {
      current = false;
    };
  }, [program]);
  return still;
}

/** After an effect is saved, its still is drawn again. */
export function forgetEffectStill(id: string) {
  useStills.setState({ [id]: undefined });
}

export type EffectRun = { state: "running" } | { state: "failed"; error: ScriptError };

/**
 * The one key effect preview, drawing `effect` while it isn't null: started again whenever `key`
 * changes. `press` sends a key of the layout going down or up; `picture` is what's drawn now.
 */
/** `picture` changes every frame while a key effect plays, so only the components that read it with `useLatest` draw again. */
export function useEffectPreview(effect: PreviewedEffect | null, key: string, onLog?: (text: string) => void) {
  const [picture] = useState(() => new Latest<EffectPicture | null>(null));
  const [run, setRun] = useState<EffectRun>({ state: "running" });
  const current = useRef<number | null>(null);
  const log = useRef(onLog);
  log.current = onLog;
  const latest = useRef(effect);
  latest.current = effect;
  const stopCurrent = () => {
    if (current.current !== null) void commands.stopEffectPreview(current.current);
    current.current = null;
  };

  useEffect(() => {
    const listening = events.effectPreviewUpdate.listen(({ payload }) => {
      if (payload.run !== current.current) return;
      const change = payload.change;
      switch (change.state) {
        case "frame":
          return picture.set(change.picture);
        case "cleared":
          return picture.set(null);
        case "log":
          return log.current?.(change.text);
        case "failed":
          picture.set(null);
          return setRun({ state: "failed", error: change.error });
      }
    });
    return () => {
      void listening.then((unlisten) => unlisten());
      stopCurrent();
    };
  }, []);

  useEffect(() => {
    const wanted = latest.current;
    picture.set(null);
    setRun({ state: "running" });
    if (!wanted) {
      stopCurrent();
      return;
    }
    const started = nextPreviewRun();
    current.current = started;
    void commands.previewEffect(started, wanted).then((result) => {
      if (result.status === "error" && current.current === started) {
        setRun({ state: "failed", error: { file: null, line: null, message: describeLibraryError(result.error), syntax: false } });
      }
    });
  }, [key]);

  const press = (index: number, down: boolean) => void commands.pressEffectKey(index, down);
  return { picture, run, press };
}
