import { useEffect, useEffectEvent, useRef, useState } from "react";
import { useLibraryChangeCount } from "./applying";
import { commands, type Layer, type LayerItem, type LibraryError } from "./bindings";
import { reloadLayers, type LayerDraft, type OpenedLayer } from "./keyLayers";
import { useSavingOver } from "./savingOver";
import { newSubLayer } from "./subLayers";
import { t } from "./texts";

type Loaded = { state: "loading" } | { state: "ready" } | { state: "failed"; error: LibraryError };

const EMPTY_LAYER: Layer = { title: t("layers.newLayer"), version: "1.0.0", sets: {}, sub_layers: [newSubLayer("main", "fixed")], keyboard_script: "" };

const openedFrom = (item: LayerItem): OpenedLayer => ({ title: item.layer.title, text: JSON.stringify(item.layer), revision: item.revision });

async function findLayer(id: string): Promise<LayerItem | LibraryError> {
  const result = await commands.listLayers();
  if (result.status === "error") return result.error;
  const { layers, unreadable } = result.data;
  const broken = unreadable.find((l) => l.id === id);
  return layers.find((l) => l.id === id) ?? (broken ? { kind: "unreadable", id, why: broken.why } : { kind: "not_found", id });
}

/** What a draft that comes back from the key set picker was opened from, whatever is on disk by now. */
function draftOpened(draft: LayerDraft, found: LayerItem | null): OpenedLayer | null {
  if (found && JSON.stringify(found.layer) === JSON.stringify(draft.layer)) return openedFrom(found);
  return draft.opened;
}

type Told = {
  /** A new layer was saved, and this is its id. */
  created: (id: string) => void;
  /** The layer is now as it is on disk, without what was edited here. */
  replaced: () => void;
};

/** A layer as its editor opens, edits and saves it. Without an `id` it's a new one. */
export function useLayerSource(id: string | undefined, draft: LayerDraft | null, { created, replaced }: Told) {
  const [loaded, setLoaded] = useState<Loaded>(id ? { state: "loading" } : { state: "ready" });
  const [layer, setLayer] = useState<Layer>(draft?.layer ?? EMPTY_LAYER);
  const [opened, setOpened] = useState<OpenedLayer | null>(null);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const { asked, saveOver } = useSavingOver();
  const changes = useLibraryChangeCount();
  const dirty = opened?.text !== JSON.stringify(layer);

  const show = (item: LayerItem) => {
    setLayer(item.layer);
    setOpened(openedFrom(item));
    setProblem(null);
  };
  const replace = (item: LayerItem) => {
    show(item);
    replaced();
  };

  useEffect(() => {
    if (!id) return;
    const mine = draft?.editor === `/layers/${id}` ? draft : null;
    void findLayer(id).then((found) => {
      const item = "kind" in found ? null : found;
      if (mine?.opened) {
        setLayer(mine.layer);
        setOpened(draftOpened(mine, item));
      } else if ("kind" in found) return setLoaded({ state: "failed", error: found });
      else show(found);
      setLoaded({ state: "ready" });
    });
  }, [id, draft]);

  const latest = useRef({ dirty, revision: opened?.revision });
  useEffect(() => {
    latest.current = { dirty, revision: opened?.revision };
  });
  const saving = useRef(false);

  const showNewer = useEffectEvent(async () => {
    const before = latest.current;
    if (!id || loaded.state !== "ready" || before.dirty || saving.current) return;
    const found = await findLayer(id);
    if ("kind" in found) return console.error("looking for a newer layer:", found);
    const now = latest.current;
    if (!now.dirty && !saving.current && now.revision === before.revision && found.revision !== now.revision) replace(found);
  });
  useEffect(() => {
    if (changes > 0) void showNewer();
  }, [changes]);

  const saveNew = async () => {
    const result = await commands.createLayer(layer);
    if (result.status === "error") {
      setProblem(result.error);
      return null;
    }
    await reloadLayers();
    created(result.data);
    return result.data;
  };

  const saveChanges = async (id: string, revision: string) => {
    const outcome = await saveOver(revision, (over) => commands.saveLayer(id, over, layer));
    switch (outcome.state) {
      case "saved":
        setOpened({ title: layer.title, text: JSON.stringify(layer), revision: outcome.data });
        setProblem(null);
        await reloadLayers();
        return id;
      case "failed":
        setProblem(outcome.error);
        return null;
      case "use disk": {
        const found = await findLayer(id);
        if ("kind" in found) setProblem(found);
        else replace(found);
        return null;
      }
      case "canceled":
        return null;
    }
  };

  /** Saves the layer. Its id once it's on disk as it is here, else null. */
  const save = async (): Promise<string | null> => {
    if (saving.current) return null;
    saving.current = true;
    try {
      return await (id && opened ? saveChanges(id, opened.revision) : saveNew());
    } finally {
      saving.current = false;
    }
  };

  const change = (next: Layer | ((now: Layer) => Layer)) => {
    setLayer(next);
    setProblem(null);
  };

  const pack = async () => {
    const saved = id && !dirty ? id : await save();
    if (!saved) return;
    const result = await commands.exportPackage(saved);
    if (result.status === "error") setProblem(result.error);
  };

  return { loaded, layer, change, opened, dirty, problem, save, pack, asked };
}
