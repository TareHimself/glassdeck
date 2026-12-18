import { DndContext, type DragEndEvent, type DragOverEvent } from "@dnd-kit/core";
import { useEffect, useState, type ReactNode } from "react";
import { Box, FileButton, Group, Stack, Text, Title } from "@mantine/core";
import { useLocation, useNavigate, useParams } from "react-router";
import { commands, type KeySetSummary, type Layer, type LibraryError, type PanelLayout, type Placed, type Value } from "../bindings";
import { useBack } from "../components/PageHeader";
import { KeyPreview, type CapLook } from "../components/KeyPreview";
import { Problem } from "../components/Problem";
import { itemsOf, keyOf, layerDraftOf, reloadLayers, useFaces, useKeySets, withLayerDraft, withoutDraft } from "../keyLayers";
import { describeLibraryError } from "../library";
import { Card } from "../components/Card";
import { Button } from "../components/Button";
import { Input } from "../components/Input";
import { DragGhost, KeyChip, KeyIcon, LayerBack, LayerName, SetRow, layerClass, type ChipData } from "../components/LayerEditorParts";
import { announcements, underPointer, useDragSensors } from "../components/Drag";

const LIBRARY = { to: "/layers", label: "Layers" };
const ALL_KEYS = "all";
const MAX_PICTURE_BYTES = 256 * 1024;
const BUILT_IN = "builtin";
const PLUS = (
  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" aria-hidden="true">
    <path d="M12 5v14M5 12h14" />
  </svg>
);

type Loaded = { state: "loading" } | { state: "ready" } | { state: "failed"; error: LibraryError };

const EMPTY_LAYER: Layer = { name: "New layer", sets: {}, slots: {} };

/** A key being dragged from the palette, and the key under it that it would land on. */
type Dragged = ChipData & { over: number | null };

const PLACED = announcements("placed on");

function setTitle(sets: KeySetSummary[], id: string): string {
  return sets.find((s) => s.id === id)?.title ?? id;
}

function readPicture(file: File): Promise<string> {
  return new Promise((done, failed) => {
    const reader = new FileReader();
    reader.onload = () => done(String(reader.result).replace(/^data:[^,]*,/, ""));
    reader.onerror = () => failed(reader.error);
    reader.readAsDataURL(file);
  });
}

/** The options a built-in key needs: Send's code and label, Image's picture. Other keys have none yet. */
function PlacedOptions({ placed, onChange }: { placed: Placed; onChange: (options: Record<string, Value>) => void }) {
  const [tooBig, setTooBig] = useState(false);
  const text = (name: string) => (typeof placed.options[name] === "string" ? (placed.options[name] as string) : "");
  const set = (name: string, value: Value) => onChange({ ...placed.options, [name]: value });
  if (placed.set === BUILT_IN && placed.key === "send") {
    return (
      <>
        <Field label="Code">
          <Input variant="code" value={text("code")} placeholder="KC_F13" spellCheck={false} onChange={(e) => set("code", e.target.value.trim().toUpperCase())} />
        </Field>
        <Field label="Label">
          <Input variant="compact" value={text("label")} onChange={(e) => set("label", e.target.value)} />
        </Field>
      </>
    );
  }
  if (placed.set === BUILT_IN && placed.key === "image") {
    const picture = text("picture");
    return (
      <Stack gap="sm">
        <Text fz="xs" fw={600} c="dimmed">
          Picture
        </Text>
        <Group gap="md">
          {picture && <img className={layerClass.picture} alt="The key's picture" src={`data:image/png;base64,${picture}`} />}
          <FileButton
            accept="image/png"
            onChange={async (file) => {
              if (!file) return;
              const big = file.size > MAX_PICTURE_BYTES;
              setTooBig(big);
              if (!big) set("picture", await readPicture(file));
            }}
          >
            {(props) => (
              <Button size="sm" {...props}>
                {picture ? "Change" : "Choose a PNG"}
              </Button>
            )}
          </FileButton>
        </Group>
        {tooBig && (
          <Text fz="xs" c="var(--danger)">
            The picture is over 256 KiB
          </Text>
        )}
      </Stack>
    );
  }
  return null;
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Stack component="label" gap="sm">
      <Text span fz="xs" fw={600} c="dimmed">
        {label}
      </Text>
      {children}
    </Stack>
  );
}

/** One layer: which keys it places where, from the key sets it uses. */
export function LayerEditor() {
  const back = useBack(LIBRARY);
  const location = useLocation();
  const navigate = useNavigate();
  const { id } = useParams();
  const [handed] = useState(() => layerDraftOf(location.state));
  const sets = itemsOf(useKeySets());
  const faceOf = useFaces(sets);
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [loaded, setLoaded] = useState<Loaded>(id ? { state: "loading" } : { state: "ready" });
  const [layer, setLayer] = useState<Layer>(handed?.layer ?? EMPTY_LAYER);
  const [saved, setSaved] = useState<string | null>(null);
  const [slot, setSlot] = useState<number | null>(null);
  const [dragged, setDragged] = useState<Dragged | null>(null);
  const sensors = useDragSensors();
  const [filter, setFilter] = useState(handed?.picked ?? ALL_KEYS);
  const [problem, setProblem] = useState<LibraryError | null>(null);

  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  useEffect(() => {
    if (!id) return;
    void commands.listLayers().then((result) => {
      if (result.status === "error") return setLoaded({ state: "failed", error: result.error });
      const found = result.data.layers.find((l) => l.id === id);
      if (!found) return setLoaded({ state: "failed", error: { kind: "not_found", id } });
      setLayer(handed?.editor === `/layers/${id}` ? handed.layer : found.layer);
      setSaved(JSON.stringify(found.layer));
      setLoaded({ state: "ready" });
    });
  }, [id, handed]);

  useEffect(() => {
    if (!layout || slot !== null || loaded.state !== "ready") return;
    const first = layout.slots.findIndex((s) => s !== null && s in layer.slots);
    setSlot(first === -1 ? 0 : first);
  }, [layout, layer, slot, loaded.state]);

  if (loaded.state === "failed")
    return (
      <Stack gap="lg">
        <LayerBack to={back.to} label={back.label} />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </Stack>
    );
  if (loaded.state === "loading" || !layout) return null;

  const dirty = saved !== JSON.stringify(layer);
  const slotNameAt = (i: number) => layout.slots[i] ?? null;
  const placedAt = (i: number) => {
    const name = slotNameAt(i);
    return name ? layer.slots[name] : undefined;
  };
  const change = (next: Layer) => {
    setLayer(next);
    setProblem(null);
  };

  const save = async () => {
    const result = await commands.saveLayer(id ?? null, layer);
    if (result.status === "error") return setProblem(result.error);
    setSaved(JSON.stringify(layer));
    await reloadLayers();
    if (!id) void navigate(`/layers/${result.data}`, { replace: true, state: withoutDraft(location.state) });
  };

  const press = (i: number) => {
    const name = slotNameAt(i);
    if (!name) return;
    setSlot(i);
  };

  const keyUnder = (event: DragOverEvent): number | null => {
    const over = event.over?.data.current as { key: number } | undefined;
    return over ? over.key : null;
  };
  const follow = (event: DragOverEvent) => {
    const { set, key } = event.active.data.current as ChipData;
    setDragged({ set, key, over: keyUnder(event) });
  };
  const place = (event: DragEndEvent) => {
    setDragged(null);
    const chip = event.active.data.current as ChipData;
    const target = keyUnder(event);
    const name = target === null ? null : slotNameAt(target);
    if (target === null || !name) return;
    setLayer((l) => ({ ...l, slots: { ...l.slots, [name]: { set: chip.set, key: chip.key, options: {} } } }));
    setProblem(null);
    setSlot(target);
  };

  const looks: CapLook[] = layout.keys.map((_, i) => {
    const placed = placedAt(i);
    const isFn = slotNameAt(i) === null;
    return {
      cap: placed ? { kind: "placed", face: faceOf(placed.set, placed.key), title: keyOf(sets, placed.set, placed.key)?.key.title ?? placed.key } : { kind: "plain" },
      background: isFn ? "var(--fn-dim)" : undefined,
      border: dragged?.over === i ? "2px dashed var(--slot-ring)" : i === slot ? "2px solid var(--slot-ring)" : placed ? "2px solid var(--accent-soft)" : undefined,
    };
  });

  const layerSets = Object.keys(layer.sets);
  const keyCount = (setId: string) => sets.find((s) => s.id === setId)?.keys.length ?? 0;
  const removeSet = (setId: string) => {
    const { [setId]: _gone, ...rest } = layer.sets;
    const slots = Object.fromEntries(Object.entries(layer.slots).filter(([, p]) => p.set !== setId));
    change({ ...layer, sets: rest, slots });
    setFilter(ALL_KEYS);
  };
  const addSet = () => void navigate("/choose/key-set", { state: withLayerDraft(withoutDraft(location.state), { layer, editor: location.pathname, picked: null }) });
  const palette = layerSets
    .filter((setId) => filter === ALL_KEYS || filter === setId)
    .flatMap((setId) => (sets.find((s) => s.id === setId)?.keys ?? []).map((key) => ({ setId, key })));
  const placedCount = Object.keys(layer.slots).length;
  const current = slot === null ? undefined : placedAt(slot);
  const currentKey = current ? keyOf(sets, current.set, current.key) : null;
  const slotLabel = slot === null ? "" : layout.labels[slot] || "Space";

  const removePlaced = () => {
    const name = slot === null ? null : slotNameAt(slot);
    if (!name) return;
    const { [name]: _gone, ...rest } = layer.slots;
    change({ ...layer, slots: rest });
  };
  const draggedTitle = dragged ? (keyOf(sets, dragged.set, dragged.key)?.key.title ?? dragged.key) : "";

  return (
    <DndContext sensors={sensors} collisionDetection={underPointer} accessibility={{ announcements: PLACED }} onDragStart={follow} onDragOver={follow} onDragEnd={place} onDragCancel={() => setDragged(null)}>
      <Stack h="100%" mih={600} gap="lg">
        <Group component="header" gap="12px 16px">
          <LayerBack to={back.to} label={back.label} />
          <LayerName value={layer.name} onChange={(name) => change({ ...layer, name })} />
          <Button variant={dirty || !id ? "primary" : "done"} onClick={() => void (dirty || !id ? save() : undefined)}>
            {dirty || !id ? "Save" : "Saved"}
          </Button>
        </Group>
        {problem && <Problem>{describeLibraryError(problem)}</Problem>}

        <Group align="stretch" gap="xl" wrap="nowrap" flex={1} mih={0}>
          <Stack component="section" aria-label="Layer preview" gap="md" flex={1} miw={0} mih={0}>
            <div className={layerClass.fit}>
              <KeyPreview layout={layout} label="Layer" looks={looks} onPress={press} takesDrop={(i) => slotNameAt(i) !== null} />
            </div>
            <Group gap="8px 12px" mih={36} justify="flex-end">
              <Text fz="sm" c="dimmed">
                {placedCount} {placedCount === 1 ? "key placed" : "keys placed"}
              </Text>
            </Group>
          </Stack>

          <Stack component="aside" gap="lg" w={320} mih={0} style={{ flex: "none", overflowY: "auto" }}>
            <Card label={slotLabel}>
              <Title order={2} fz="lg" fw={600}>
                {slotLabel}
              </Title>
              {current ? (
                <>
                  <Group gap="md" wrap="nowrap">
                    <KeyIcon face={faceOf(current.set, current.key)} title={currentKey?.key.title ?? current.key} size="big" />
                    <Box flex={1} miw={0}>
                      <Text fw={500}>{currentKey?.key.title ?? current.key}</Text>
                      <Text fz="xs" c="dimmed">
                        {setTitle(sets, current.set)}
                      </Text>
                    </Box>
                  </Group>
                  <Group justify="space-between" gap="md" fz="sm">
                    <Text span inherit c="dimmed">
                      Default action
                    </Text>
                    <Text span inherit fw={500} c={currentKey?.key.prevents_default ? "var(--prevents)" : undefined}>
                      {currentKey?.key.prevents_default ? "Prevented" : "Sent"}
                    </Text>
                  </Group>
                  <PlacedOptions
                    key={`${slot}/${current.set}/${current.key}`}
                    placed={current}
                    onChange={(options) => {
                      const name = slot === null ? null : slotNameAt(slot);
                      if (name) change({ ...layer, slots: { ...layer.slots, [name]: { ...current, options } } });
                    }}
                  />
                  <Button variant="danger" size="compact" onClick={removePlaced}>
                    Remove from this layer
                  </Button>
                </>
              ) : (
                <Text fz="sm" c="dimmed">
                  Nothing here in this layer. Drag a key here from below.
                </Text>
              )}
            </Card>
          </Stack>
        </Group>

        <section aria-label="Key sets in this layer" className={layerClass.sets}>
          <div className={layerClass.setList}>
            <div className={layerClass.setRows}>
              {[ALL_KEYS, ...layerSets].map((setId) => {
                const all = setId === ALL_KEYS;
                return (
                  <SetRow
                    key={setId}
                    name={all ? "All keys" : setTitle(sets, setId)}
                    count={all ? layerSets.reduce((n, s) => n + keyCount(s), 0) : keyCount(setId)}
                    on={filter === setId}
                    onPick={() => setFilter(setId)}
                    onRemove={all ? null : () => removeSet(setId)}
                  />
                );
              })}
            </div>
            <div className={layerClass.addSet}>
              <Button size="sm" onClick={addSet}>
                {PLUS}
                Add key set
              </Button>
            </div>
          </div>
          <div className={layerClass.palette}>
            {palette.map(({ setId, key }) => (
              <KeyChip key={`${setId}/${key.id}`} chip={{ set: setId, key: key.id }} title={key.title} setName={setTitle(sets, setId)} face={faceOf(setId, key.id)} prevents={key.prevents_default} />
            ))}
            {palette.length === 0 && (
              <Text fz="sm" c="var(--faint)" style={{ gridColumn: "1 / -1" }}>
                Add a key set to pick its keys.
              </Text>
            )}
          </div>
        </section>
        <DragGhost>
          {dragged && (
            <>
              <KeyIcon face={faceOf(dragged.set, dragged.key)} title={draggedTitle} />
              <Text fz="sm" truncate>
                {draggedTitle}
              </Text>
            </>
          )}
        </DragGhost>
      </Stack>
    </DndContext>
  );
}
