import { useEffect, useState } from "react";
import { Link, useLocation, useNavigate, useParams } from "react-router";
import { commands, type KeySetSummary, type Layer, type LibraryError, type PanelLayout, type Placed, type Value } from "../bindings";
import { useBack } from "../components/PageHeader";
import { KeyPreview, type CapLook } from "../components/KeyPreview";
import { Problem } from "../components/Problem";
import { iconOf, itemsOf, keyOf, keysLabel, reloadLayers, useKeySets } from "../keyLayers";
import { describeLibraryError } from "../library";
import styles from "./LayerEditor.module.css";

const LIBRARY = { to: "/layers", label: "Layers" };
const ALL_KEYS = "all";
const MAX_PICTURE_BYTES = 256 * 1024;
const BUILT_IN = "builtin";

type Loaded = { state: "loading" } | { state: "ready" } | { state: "failed"; error: LibraryError };

const EMPTY_LAYER: Layer = { name: "New layer", sets: {}, slots: {} };

function KeyIcon({ d, size }: { d: string | null; size: number }) {
  if (!d) return null;
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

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
  const sets = itemsOf(useKeySets());
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [loaded, setLoaded] = useState<Loaded>(id ? { state: "loading" } : { state: "ready" });
  const [layer, setLayer] = useState<Layer>(EMPTY_LAYER);
  const [saved, setSaved] = useState<string | null>(null);
  const [slot, setSlot] = useState<number | null>(null);
  const [armed, setArmed] = useState<{ set: string; key: string } | null>(null);
  const [filter, setFilter] = useState(ALL_KEYS);
  const [query, setQuery] = useState("");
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
      setLayer(found.layer);
      setSaved(JSON.stringify(found.layer));
      setLoaded({ state: "ready" });
    });
  }, [id]);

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
    if (!id) void navigate(`/layers/${result.data}`, { replace: true, state: location.state });
  };

  const press = (i: number) => {
    const name = slotNameAt(i);
    if (!name) return;
    if (armed) change({ ...layer, slots: { ...layer.slots, [name]: { set: armed.set, key: armed.key, options: {} } } });
    setSlot(i);
  };

  const looks: CapLook[] = layout.keys.map((_, i) => {
    const placed = placedAt(i);
    const isFn = slotNameAt(i) === null;
    return {
      cap: placed ? { kind: "placed", icon: iconOf(placed.set, placed.key), title: keyOf(sets, placed.set, placed.key)?.key.title ?? placed.key } : { kind: "plain" },
      background: isFn ? "rgba(6,4,20,.15)" : undefined,
      border: i === slot ? "2px solid #ffd27a" : placed ? "2px solid #8dbcff" : undefined,
      cursor: armed && !isFn ? "copy" : "pointer",
    };
  });

  const layerSets = Object.keys(layer.sets);
  const keyCount = (setId: string) => sets.find((s) => s.id === setId)?.keys.length ?? 0;
  const removeSet = (setId: string) => {
    const { [setId]: _gone, ...rest } = layer.sets;
    const slots = Object.fromEntries(Object.entries(layer.slots).filter(([, p]) => p.set !== setId));
    change({ ...layer, sets: rest, slots });
    setFilter(ALL_KEYS);
    setArmed(null);
  };
  const q = query.trim().toLowerCase();
  const addable = sets.filter((s) => !(s.id in layer.sets) && s.title.toLowerCase().includes(q));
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

      <div className={styles.columns}>
        <section aria-label="Layer preview" className={styles.preview}>
          <KeyPreview layout={layout} label="Layer" looks={looks} onPress={press} />
          <div className={styles.below}>
            {armed && (
              <span className={styles.placing}>
                Click keys to place {keyOf(sets, armed.set, armed.key)?.key.title ?? armed.key}
                <button type="button" className={styles.placingDone} onClick={() => setArmed(null)}>
                  Done
                </button>
              </span>
            )}
            <span className={styles.count}>
              {placedCount} {placedCount === 1 ? "key placed" : "keys placed"}
            </span>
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
                <input type="search" className={styles.addSearch} value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Add a key set" aria-label="Search key sets" />
                {q && (
                  <div role="listbox" aria-label="Key sets" className={styles.addList}>
                    {addable.map((s) => (
                      <button
                        key={s.id}
                        type="button"
                        role="option"
                        aria-selected={false}
                        className={styles.addItem}
                        onClick={() => {
                          change({ ...layer, sets: { ...layer.sets, [s.id]: {} } });
                          setQuery("");
                          setFilter(s.id);
                        }}
                      >
                        <span className={styles.addName}>{s.title}</span>
                        <span className={styles.setCount}>{keysLabel(s.keys.length)}</span>
                      </button>
                    ))}
                    {addable.length === 0 && <span className={styles.addNone}>No key sets match</span>}
                  </div>
                )}
              </div>
            </div>
            <div className={styles.palette}>
              {palette.map(({ setId, key }) => {
                const on = armed?.set === setId && armed.key === key.id;
                return (
                  <button key={`${setId}/${key.id}`} type="button" className={styles.chip} aria-pressed={on} onClick={() => setArmed(on ? null : { set: setId, key: key.id })}>
                    <span className={styles.chipIcon}>
                      <KeyIcon d={iconOf(setId, key.id)} size={16} />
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
        </section>

        <aside className={styles.aside}>
          <section aria-label="Key set settings" className={styles.card}>
            <h2 className={styles.cardTitle}>Key set settings</h2>
            {layerSets.map((setId) => (
              <div key={setId} className={styles.setSettings}>
                <span className={styles.setSettingsName}>{setTitle(sets, setId)}</span>
                <span className={styles.none}>No settings</span>
              </div>
            ))}
          </section>
          <section aria-label={slotLabel} className={styles.card}>
            <h2 className={styles.cardTitle}>{slotLabel}</h2>
            {current ? (
              <>
                <div className={styles.placed}>
                  <span className={styles.placedIcon}>
                    <KeyIcon d={iconOf(current.set, current.key)} size={20} />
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
              <span className={styles.empty}>Nothing here in this layer. Pick a key below the preview, then click here.</span>
            )}
          </section>
        </aside>
      </div>
    </div>
  );
}
