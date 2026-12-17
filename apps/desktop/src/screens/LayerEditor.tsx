import { useEffect, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Link, useLocation, useNavigate, useParams } from "react-router";
import { commands, type KeySetSummary, type Layer, type LibraryError, type PanelLayout, type Placed, type Value } from "../bindings";
import { useBack } from "../components/PageHeader";
import { KeyPreview, type CapLook } from "../components/KeyPreview";
import { Problem } from "../components/Problem";
import { itemsOf, keyOf, layerDraftOf, reloadLayers, useFaces, useKeySets, withLayerDraft, withoutDraft } from "../keyLayers";
import { KeyFace } from "../components/KeyFace";
import { describeLibraryError } from "../library";
import { Card } from "../components/Card";
import styles from "./LayerEditor.module.css";

const LIBRARY = { to: "/layers", label: "Layers" };
const ALL_KEYS = "all";
const MAX_PICTURE_BYTES = 256 * 1024;
const BUILT_IN = "builtin";

type Loaded = { state: "loading" } | { state: "ready" } | { state: "failed"; error: LibraryError };

const EMPTY_LAYER: Layer = { name: "New layer", sets: {}, slots: {} };

/** A key being dragged from the palette, where the pointer is, and the key under it that it would land on. */
type Dragged = { set: string; key: string; x: number; y: number; over: number | null };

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
        <label className={styles.field}>
          <span className={styles.fieldLabel}>Code</span>
          <input className={styles.input} data-mono value={text("code")} placeholder="KC_F13" spellCheck={false} onChange={(e) => set("code", e.target.value.trim().toUpperCase())} />
        </label>
        <label className={styles.field}>
          <span className={styles.fieldLabel}>Label</span>
          <input className={styles.input} value={text("label")} onChange={(e) => set("label", e.target.value)} />
        </label>
      </>
    );
  }
  if (placed.set === BUILT_IN && placed.key === "image") {
    const picture = text("picture");
    return (
      <div className={styles.field}>
        <span className={styles.fieldLabel}>Picture</span>
        <div className={styles.pictureRow}>
          {picture && <img className={styles.picture} alt="The key's picture" src={`data:image/png;base64,${picture}`} />}
          <label className={styles.pickPicture}>
            {picture ? "Change" : "Choose a PNG"}
            <input
              type="file"
              accept="image/png"
              hidden
              onChange={async (e) => {
                const file = e.target.files?.[0];
                e.target.value = "";
                if (!file) return;
                const big = file.size > MAX_PICTURE_BYTES;
                setTooBig(big);
                if (!big) set("picture", await readPicture(file));
              }}
            />
          </label>
        </div>
        {tooBig && <span className={styles.error}>The picture is over 256 KiB</span>}
      </div>
    );
  }
  return null;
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
      <div className={styles.page}>
        <Link className={styles.back} to={back.to}>
          {back.label}
        </Link>
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </div>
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

  const grab = (e: ReactPointerEvent, set: string, key: string) => {
    e.preventDefault();
    const at = (m: { clientX: number; clientY: number }): Dragged => ({ set, key, x: m.clientX, y: m.clientY, over: placeableAt(m.clientX, m.clientY) });
    setDragged(at(e));
    const move = (m: PointerEvent) => setDragged(at(m));
    const up = (m: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDragged(null);
      const target = placeableAt(m.clientX, m.clientY);
      const name = target === null ? null : slotNameAt(target);
      if (target === null || !name) return;
      setLayer((l) => ({ ...l, slots: { ...l.slots, [name]: { set, key, options: {} } } }));
      setProblem(null);
      setSlot(target);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const placeableAt = (x: number, y: number): number | null => {
    const cap = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-key]");
    const i = cap ? Number(cap.dataset.key) : null;
    return i !== null && slotNameAt(i) !== null ? i : null;
  };

  const looks: CapLook[] = layout.keys.map((_, i) => {
    const placed = placedAt(i);
    const isFn = slotNameAt(i) === null;
    return {
      cap: placed ? { kind: "placed", face: faceOf(placed.set, placed.key), title: keyOf(sets, placed.set, placed.key)?.key.title ?? placed.key } : { kind: "plain" },
      background: isFn ? "rgba(6,4,20,.15)" : undefined,
      border: dragged?.over === i ? "2px dashed #ffd27a" : i === slot ? "2px solid #ffd27a" : placed ? "2px solid #8dbcff" : undefined,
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

  return (
    <div className={styles.page}>
      <header className={styles.header}>
        <Link className={styles.back} to={back.to}>
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
            <path d="M10 3L5 8l5 5" />
          </svg>
          {back.label}
        </Link>
        <input className={styles.name} value={layer.name} onChange={(e) => change({ ...layer, name: e.target.value })} aria-label="Layer name" />
        <button type="button" className={styles.save} data-saved={!dirty && id ? true : undefined} onClick={() => void (dirty || !id ? save() : undefined)}>
          {dirty || !id ? "Save" : "Saved"}
        </button>
      </header>
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}

      <div className={styles.body}>
        <section aria-label="Layer preview" className={styles.previewColumn}>
          <div className={styles.fit}>
            <KeyPreview layout={layout} label="Layer" looks={looks} onPress={press} />
          </div>
          <div className={styles.below}>
            <span className={styles.count}>
              {placedCount} {placedCount === 1 ? "key placed" : "keys placed"}
            </span>
          </div>
        </section>

        <aside className={styles.aside}>
          <Card label={slotLabel} title={slotLabel}>
            {current ? (
              <>
                <div className={styles.placed}>
                  <span className={styles.placedIcon}>
                    <KeyFace face={faceOf(current.set, current.key)} title={currentKey?.key.title ?? current.key} icon="20px" />
                  </span>
                  <span className={styles.placedText}>
                    <span className={styles.placedTitle}>{currentKey?.key.title ?? current.key}</span>
                    <span className={styles.placedSet}>{setTitle(sets, current.set)}</span>
                  </span>
                </div>
                <div className={styles.defaultAction}>
                  <span className={styles.defaultLabel}>Default action</span>
                  <span className={styles.defaultValue} data-prevented={currentKey?.key.prevents_default || undefined}>
                    {currentKey?.key.prevents_default ? "Prevented" : "Sent"}
                  </span>
                </div>
                <PlacedOptions
                  key={`${slot}/${current.set}/${current.key}`}
                  placed={current}
                  onChange={(options) => {
                    const name = slot === null ? null : slotNameAt(slot);
                    if (name) change({ ...layer, slots: { ...layer.slots, [name]: { ...current, options } } });
                  }}
                />
                <button
                  type="button"
                  className={styles.unplace}
                  onClick={() => {
                    const name = slot === null ? null : slotNameAt(slot);
                    if (!name) return;
                    const { [name]: _gone, ...rest } = layer.slots;
                    change({ ...layer, slots: rest });
                  }}
                >
                  Remove from this layer
                </button>
              </>
            ) : (
              <span className={styles.empty}>Nothing here in this layer. Drag a key here from below.</span>
            )}
          </Card>
        </aside>
      </div>

      <section aria-label="Key sets in this layer" className={styles.sets}>
        <div className={styles.setList}>
          <div className={styles.setRows}>
            {[ALL_KEYS, ...layerSets].map((setId) => {
              const on = filter === setId;
              const all = setId === ALL_KEYS;
              const name = all ? "All keys" : setTitle(sets, setId);
              return (
                <div key={setId} className={styles.setRow} data-on={on || undefined}>
                  <button type="button" className={styles.setPick} aria-pressed={on} onClick={() => setFilter(setId)}>
                    <span className={styles.setName}>{name}</span>
                    <span className={styles.setCount}>{all ? layerSets.reduce((n, s) => n + keyCount(s), 0) : keyCount(setId)}</span>
                  </button>
                  {!all && (
                    <button type="button" className={styles.setRemove} aria-label={`Take ${name} out of this layer`} onClick={() => removeSet(setId)}>
                      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
                        <path d="M6 6l12 12M18 6L6 18" />
                      </svg>
                    </button>
                  )}
                </div>
              );
            })}
          </div>
          <div className={styles.addSet}>
            <button type="button" className={styles.addButton} onClick={addSet}>
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" aria-hidden="true">
                <path d="M12 5v14M5 12h14" />
              </svg>
              Add key set
            </button>
          </div>
        </div>
        <div className={styles.palette}>
          {palette.map(({ setId, key }) => {
            const held = dragged?.set === setId && dragged.key === key.id;
            return (
              <button key={`${setId}/${key.id}`} type="button" className={styles.chip} data-held={held || undefined} aria-label={`Drag ${key.title} onto a key`} onPointerDown={(e) => grab(e, setId, key.id)}>
                <span className={styles.chipIcon}>
                  <KeyFace face={faceOf(setId, key.id)} title={key.title} icon="16px" />
                </span>
                <span className={styles.chipText}>
                  <span className={styles.chipTitle}>{key.title}</span>
                  <span className={styles.chipSet}>{setTitle(sets, setId)}</span>
                </span>
                {key.prevents_default && <span className={styles.prevents} title="Prevents the key's default action" />}
              </button>
            );
          })}
          {palette.length === 0 && <span className={styles.noPalette}>Add a key set to pick its keys.</span>}
        </div>
      </section>
      {dragged && (
        <div className={styles.ghost} style={{ left: dragged.x, top: dragged.y }} aria-hidden="true">
          <span className={styles.chipIcon}>
            <KeyFace face={faceOf(dragged.set, dragged.key)} title={keyOf(sets, dragged.set, dragged.key)?.key.title ?? dragged.key} icon="16px" />
          </span>
          <span className={styles.chipTitle}>{keyOf(sets, dragged.set, dragged.key)?.key.title ?? dragged.key}</span>
        </div>
      )}
    </div>
  );
}
