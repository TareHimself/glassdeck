import { DndContext, type DragEndEvent, type DragOverEvent } from "@dnd-kit/core";
import { useState } from "react";
import { useLocation, useNavigate, useParams } from "react-router";
import type { Layer, PanelLayout, Placed, Value } from "../bindings";
import { ChangedOnDisk } from "../components/ChangedOnDisk";
import { announcements, underPointer, useDragSensors } from "../components/Drag";
import { KeyPreview, type CapLook } from "../components/KeyPreview";
import { DragGhost, KeyIcon, LayerBack, layerClass, LayerName, type ChipData } from "../components/LayerEditorParts";
import { LayerKeySets } from "../components/LayerKeySets";
import { useLayerOptions } from "../components/LayerOptions";
import { useBack } from "../components/PageHeader";
import { PlacedKeyTab } from "../components/PlacedKeyTab";
import { Problem } from "../components/Problem";
import { NewSubLayerDialog, RenameSubLayerDialog } from "../components/SubLayerDialog";
import { SubLayerList, type SubLayerActions } from "../components/SubLayerList";
import { itemsOf, keyOf, layerDraftOf, placedOf, useFaces, useKeySets, usePlacedFaces, withLayerDraft, withoutDraft, type LayerDraft } from "../keyLayers";
import { useLayerSource } from "../layerSource";
import { describeLibraryError } from "../libraryErrors";
import { usePanelLayout } from "../panelLayout";
import { renamedEverywhere, renamedText } from "../subLayerRefs";
import { inserted, moved, newSubLayer, removed, slotsOf, toggled, withKeys, withoutSet } from "../subLayers";
import { Button, Card, Inline, Input, SettingLabel, Stack, Tabs, Text, Toast, useUndoToast, type UndoToast } from "../ui";
import { t } from "../texts";

const LIBRARY = { to: "/layers", label: t("common.layers") };

/** A key being dragged from the palette, and the key under it that it would land on. */
type Dragged = ChipData & { over: number | null };

type Asking = { state: "new" } | { state: "rename"; name: string };

type Source = ReturnType<typeof useLayerSource>;

const PLACED = announcements("drag.placedOn");

const TAB_NOTE = "font-regular text-faint";

/** One layer: its sub-layers, and which keys each puts where, from the key sets the layer uses. */
export function LayerEditor() {
  const back = useBack(LIBRARY);
  const location = useLocation();
  const navigate = useNavigate();
  const { id } = useParams();
  const [handed] = useState(() => layerDraftOf(location.state));
  const layout = usePanelLayout();
  const [toast, setToast] = useUndoToast();
  const source = useLayerSource(id, handed, {
    created: (made) => void navigate(`/layers/${made}`, { replace: true, state: withoutDraft(location.state) }),
    replaced: () => setToast(null),
  });
  const { loaded, layer, change, opened, dirty, problem } = source;
  const unsaved = dirty || !id;

  const editScript = async () => {
    const saved = id && !dirty ? id : await source.save();
    if (saved) void navigate(`/layers/${saved}/script`, { state: withoutDraft(location.state) });
  };

  if (loaded.state === "failed")
    return (
      <Stack gap="lg">
        <LayerBack to={back.to} label={back.label} />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </Stack>
    );
  if (loaded.state === "loading" || !layout) return null;

  return (
    <Stack gap="lg" className="relative h-full" style={{ minHeight: 600 }}>
      <Inline wrap as="header" className="gap-x-lg gap-y-md">
        <LayerBack to={back.to} label={back.label} />
        <LayerName value={layer.title} onChange={(title) => change((l) => ({ ...l, title }))} />
        <Inline gap="sm">
          <SettingLabel htmlFor="layer-version">{t("common.version")}</SettingLabel>
          <Input id="layer-version" variant="code" style={{ width: 88 }} spellCheck={false} value={layer.version} onChange={(e) => change((l) => ({ ...l, version: e.target.value }))} />
        </Inline>
        <Button onClick={() => void source.pack()}>{t("common.packDeck")}</Button>
        <Button onClick={() => void editScript()}>{t("layerEditor.editScript")}</Button>
        <Button variant={unsaved ? "primary" : "done"} onClick={() => void (unsaved && source.save())}>
          {unsaved ? t("common.save") : t("common.saved")}
        </Button>
      </Inline>
      {opened && <ChangedOnDisk title={opened.title} asked={source.asked} />}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <LayerKeys
        layer={layer}
        change={change}
        layout={layout}
        handed={handed}
        onAddSet={(subLayer) => void navigate("/choose/key-set", { state: withLayerDraft(withoutDraft(location.state), { layer, editor: location.pathname, subLayer, picked: null, opened }) })}
        onToast={setToast}
      />
      <Toast toast={toast} onClose={() => setToast(null)} bottom={256} />
    </Stack>
  );
}

/** The sub-layer whose keys are being edited, and the steps that change which there are. */
function useSubLayers({ layer, change, handed, onToast }: LayerKeysProps, onPick: () => void) {
  const [picked, setPicked] = useState(handed?.subLayer ?? null);
  const [asking, setAsking] = useState<Asking | null>(null);
  const current = layer.sub_layers.find((s) => s.name === picked) ?? layer.sub_layers[0] ?? newSubLayer("main", "fixed");
  const names = layer.sub_layers.map((s) => s.name);

  const actions: SubLayerActions = {
    pick: (name) => {
      setPicked(name);
      onPick();
    },
    toggle: (name) => change((l) => toggled(l, name)),
    move: (name, to) => change((l) => moved(l, name, to)),
    add: () => setAsking({ state: "new" }),
    rename: (name) => setAsking({ state: "rename", name }),
    remove: (name) => {
      const at = names.indexOf(name);
      const gone = layer.sub_layers[at];
      if (!gone || names.length === 1) return;
      const left = names.filter((n) => n !== name);
      change((l) => removed(l, name));
      setPicked(left[Math.min(at, left.length - 1)] ?? null);
      onToast({
        text: t("layerEditor.deleted", { name }),
        undo: () => {
          change((l) => inserted(l, gone, at));
          setPicked(name);
        },
      });
    },
  };

  const add = (name: string, type: "fixed" | "dynamic") => {
    change((l) => inserted(l, newSubLayer(name, type), 0));
    setPicked(name);
    onToast(null);
    setAsking(null);
  };
  const rename = (from: string, to: string) => {
    setAsking(null);
    if (from === to) return;
    const renaming = renamedEverywhere(layer, from, to);
    change(renaming.layer);
    setPicked(to);
    onToast({
      text: renamedText(to, renaming.scriptLines),
      undo: () => {
        change(renaming.undo);
        setPicked(from);
      },
    });
  };

  const dialog =
    asking?.state === "new" ? (
      <NewSubLayerDialog others={names} onAdd={add} onClose={() => setAsking(null)} />
    ) : asking ? (
      <RenameSubLayerDialog name={asking.name} others={names.filter((n) => n !== asking.name)} onRename={(to) => rename(asking.name, to)} onClose={() => setAsking(null)} />
    ) : null;

  return { current, actions, dialog };
}

type LayerKeysProps = { layer: Layer; change: Source["change"]; layout: PanelLayout; handed: LayerDraft | null; onAddSet: (subLayer: string) => void; onToast: (toast: UndoToast | null) => void };

/** The keyboard with one sub-layer's keys on it, and what they come from. */
function LayerKeys(props: LayerKeysProps) {
  const { layer, change, layout, handed, onAddSet, onToast } = props;
  const sets = itemsOf(useKeySets());
  const [tab, setTab] = useState<"sub-layers" | "key">("sub-layers");
  const [slot, setSlot] = useState<number | null>(null);
  const [dragged, setDragged] = useState<Dragged | null>(null);
  const sensors = useDragSensors();
  const faceOf = useFaces(sets);
  const { current, actions, dialog } = useSubLayers(props, () => setTab("sub-layers"));

  const isFixed = current.keys.type === "fixed";
  const slots = slotsOf(current);
  const placedFace = usePlacedFaces(sets, [{ sets: layer.sets, slots }]);
  const pickedKey = slot === null ? null : (layout.slots[slot] ?? null);
  const placed = pickedKey ? slots[pickedKey] : undefined;
  const options = useLayerOptions(layer.sets, placed);
  const setKeys = (next: (slots: Record<string, Placed>) => Record<string, Placed>) => change((l) => withKeys(l, current.name, next));

  const press = (i: number) => {
    const name = layout.slots[i];
    if (!name) return;
    setSlot(i);
    setTab(slots[name] ? "key" : "sub-layers");
  };

  const follow = (event: DragOverEvent) => {
    const over = event.over?.data.current as { key: number } | undefined;
    setDragged({ ...(event.active.data.current as ChipData), over: over?.key ?? null });
  };
  const drop = (event: DragEndEvent) => {
    setDragged(null);
    const chip = event.active.data.current as ChipData;
    const target = (event.over?.data.current as { key: number } | undefined)?.key;
    const name = target === undefined ? null : layout.slots[target];
    const key = keyOf(sets, chip.set, chip.key)?.key;
    if (target === undefined || !name || !key) return;
    setKeys((now) => ({ ...now, [name]: placedOf(chip.set, key) }));
    setSlot(target);
    setTab("key");
  };

  const looks = layout.keys.map((_, i): CapLook => {
    const name = layout.slots[i] ?? null;
    const on = name ? slots[name] : undefined;
    return {
      cap: name && on ? { kind: "placed", face: placedFace(0, name), title: keyOf(sets, on.set, on.id)?.key.title ?? on.id } : { kind: "plain" },
      background: name === null ? "var(--fn-dim)" : undefined,
      border: dragged?.over === i ? "2px dashed var(--slot-ring)" : i === slot && isFixed ? "2px solid var(--slot-ring)" : on ? "2px solid var(--accent-soft)" : undefined,
    };
  });

  const keyOption = (path: string, value: Value) => {
    if (!pickedKey || placed?.type !== "action") return;
    setKeys((now) => ({ ...now, [pickedKey]: { ...placed, options: { ...placed.options, [path]: value } } }));
  };
  const removeKey = () => {
    setKeys((now) => Object.fromEntries(Object.entries(now).filter(([key]) => key !== pickedKey)));
    setTab("sub-layers");
  };
  const count = Object.keys(slots).length;
  const draggedTitle = dragged ? (keyOf(sets, dragged.set, dragged.key)?.key.title ?? dragged.key) : "";

  return (
    <DndContext sensors={sensors} collisionDetection={underPointer} accessibility={{ announcements: PLACED }} onDragStart={follow} onDragOver={follow} onDragEnd={drop} onDragCancel={() => setDragged(null)}>
      <Inline gap="xl" align="stretch" className="flex-1 min-h-0">
        <Stack as="section" gap="md" grow className="min-h-0" aria-label={t("layerEditor.layerPreview")}>
          <div className={layerClass.fit}>
            <KeyPreview layout={layout} label={t("layerEditor.layer")} looks={looks} onPress={press} takesDrop={(i) => isFixed && layout.slots[i] !== null} />
          </div>
          <Inline wrap justify="end" className="min-h-control-sm gap-x-md gap-y-sm">
            {isFixed && (
              <Text size="sm" tone="muted">
                {t("layerEditor.keysPlaced", { count })}
              </Text>
            )}
          </Inline>
        </Stack>

        <Stack as="aside" className="min-h-0 flex-none" style={{ width: 320 }}>
          <Card list label={t("layerEditor.layer")} className="min-h-0">
            <Tabs
              label={t("layerEditor.layer")}
              value={placed ? tab : "sub-layers"}
              onChange={setTab}
              tabs={[
                {
                  value: "sub-layers",
                  name: (
                    <>
                      {t("layerEditor.subLayers")} <span className={TAB_NOTE}>{layer.sub_layers.length}</span>
                    </>
                  ),
                  content: <SubLayerList subLayers={layer.sub_layers} picked={current.name} actions={actions} />,
                },
                {
                  value: "key",
                  name: (
                    <>
                      {t("layerEditor.key")} {placed && slot !== null && <span className={TAB_NOTE}>{layout.labels[slot] || t("common.space")}</span>}
                    </>
                  ),
                  disabled: !placed,
                  content: placed && pickedKey && <PlacedKeyTab placed={placed} sets={sets} face={placedFace(0, pickedKey)} options={options} subLayer={current.name} onOption={keyOption} onRemove={removeKey} />,
                },
              ]}
            />
          </Card>
        </Stack>
      </Inline>

      <LayerKeySets
        used={layer.sets}
        sets={sets}
        options={options}
        startWith={handed?.picked ?? null}
        canPlace={isFixed}
        onAdd={() => onAddSet(current.name)}
        onRemove={(setId) => {
          change((l) => withoutSet(l, setId));
          onToast(null);
        }}
        onOption={(setId, path, value) => change((l) => ({ ...l, sets: { ...l.sets, [setId]: { ...l.sets[setId], [path]: value } } }))}
      />
      <DragGhost>
        {dragged && (
          <>
            <KeyIcon face={faceOf(dragged.set, dragged.key)} title={draggedTitle} />
            <Text size="sm" truncate>
              {draggedTitle}
            </Text>
          </>
        )}
      </DragGhost>
      {dialog}
    </DndContext>
  );
}
