import { useEffect, useState } from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router";
import { commands, type KeySetSummary, type LayerItem, type LibraryError, type PanelLayout } from "../bindings";
import type { Face } from "../keyLayers";
import { setDraft, useSeededDraft } from "../draft";
import { KEY_LAYERS_PATH } from "./OverviewHeader";
import { stackOf, viewOf, withStack } from "./KeyLayersTab";
import { MiniKeyboard } from "../components/KeyPreview";
import { Problem } from "../components/Problem";
import { itemsOf, keyOf, keysLabel, reloadLayers, useFaces, useKeySets, useLayers } from "../keyLayers";
import { describeLibraryError } from "../library";
import pageStyles from "../components/Page.module.css";
import styles from "./KeyLibrary.module.css";

function TrashIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 6h18" />
      <path d="M8 6V4h8v2" />
      <path d="M19 6l-1 14H6L5 6" />
      <path d="M10 11v6M14 11v6" />
    </svg>
  );
}

type CardUse = { kind: "edit"; onDelete: () => void } | { kind: "add"; added: boolean; onAdd: () => void };

function LayerCard({ item, layout, sets, faceOf, use }: { item: LayerItem; layout: PanelLayout | null; sets: KeySetSummary[]; faceOf: (set: string, key: string) => Face | null; use: CardUse }) {
  const { id, layer } = item;
  return (
    <article className={styles.card} aria-label={layer.name}>
      {layout && (
        <MiniKeyboard
          layout={layout}
          label={`${layer.name} on the keyboard`}
          placed={(i) => {
            const slot = layout.slots[i];
            const placed = slot ? layer.slots[slot] : undefined;
            return placed ? { face: faceOf(placed.set, placed.key), title: keyOf(sets, placed.set, placed.key)?.key.title ?? placed.key } : null;
          }}
        />
      )}
      <div className={styles.nameRow}>
        <h2 className={styles.name}>{layer.name}</h2>
      </div>
      <div className={styles.footer}>
        <span className={styles.count}>{keysLabel(Object.keys(layer.slots).length)}</span>
        {use.kind === "edit" && (
          <>
            <Link className={styles.edit} to={`/layers/${id}`} aria-label={`Edit ${layer.name}`}>
              Edit
            </Link>
            <button type="button" className={styles.delete} aria-label={`Delete ${layer.name}`} title="Delete layer" onClick={use.onDelete}>
              <TrashIcon />
            </button>
          </>
        )}
        {use.kind === "add" && use.added && <span className={styles.inLayer}>Added</span>}
        {use.kind === "add" && !use.added && (
          <button type="button" className={styles.add} aria-label={`Add ${layer.name}`} onClick={use.onAdd}>
            Add
          </button>
        )}
      </div>
    </article>
  );
}

function usePanelLayout(): PanelLayout | null {
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);
  return layout;
}

function useLayerSearch(layers: LayerItem[]) {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = layers.filter((l) => !q || l.layer.name.toLowerCase().includes(q));
  const box = <input type="search" className={styles.search} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${layers.length} layers`} aria-label="Search layers" />;
  const none = q && shown.length === 0 ? <p className={styles.none}>No layers match “{query}”</p> : null;
  return { shown, box, none };
}

/** The library's key layers: each to edit or delete, and new ones made here. */
export function Layers() {
  const listed = useLayers();
  const sets = itemsOf(useKeySets());
  const faceOf = useFaces(sets);
  const layout = usePanelLayout();
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const { shown, box, none } = useLayerSearch(itemsOf(listed));

  const remove = async (id: string) => {
    const result = await commands.deleteLayer(id);
    setProblem(result.status === "error" ? result.error : null);
    await reloadLayers();
  };

  return (
    <div className={pageStyles.page}>
      <header className={styles.header}>
        <h1 className={styles.title}>Layers</h1>
        <div className={styles.spacer} />
        {box}
        <Link className={styles.new} to="/layers/new">
          New layer
        </Link>
      </header>

      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {listed.state === "ready" &&
        listed.unreadable.map(({ id, reason }) => (
          <Problem key={id}>
            {id}: {reason}
          </Problem>
        ))}

      <div className={styles.grid}>
        {shown.map((item) => (
          <LayerCard key={item.id} item={item} layout={layout} sets={sets} faceOf={faceOf} use={{ kind: "edit", onDelete: () => void remove(item.id) }} />
        ))}
      </div>
      {none}
    </div>
  );
}

/** The library in select mode, from the key layers tab's add button: adding one puts it in that stack and goes back. */
export function ChooseLayer() {
  const location = useLocation();
  const navigate = useNavigate();
  const draft = useSeededDraft();
  const listed = useLayers();
  const sets = itemsOf(useKeySets());
  const faceOf = useFaces(sets);
  const layout = usePanelLayout();
  const { shown, box, none } = useLayerSearch(itemsOf(listed));
  const view = viewOf(location.state);
  if (!location.state) return <Navigate to={KEY_LAYERS_PATH} replace />;
  const stack = draft ? stackOf(draft, view) : [];

  const back = (added?: string) => void navigate(KEY_LAYERS_PATH, { state: { view, added } });
  const add = (id: string) => {
    setDraft((d) => withStack(d, view, [...stackOf(d, view), { layer: id, priority: "normal", controlled: false }]));
    back(id);
  };

  return (
    <div className={pageStyles.page}>
      <header className={styles.header}>
        <div>
          <button type="button" className={styles.backLink} onClick={() => back()}>
            ← Key layers
          </button>
          <h1 className={styles.title}>Add a layer</h1>
        </div>
        <div className={styles.spacer} />
        {box}
      </header>
      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      <div className={styles.grid}>
        {shown.map((item) => (
          <LayerCard key={item.id} item={item} layout={layout} sets={sets} faceOf={faceOf} use={{ kind: "add", added: stack.some((e) => e.layer === item.id), onAdd: () => add(item.id) }} />
        ))}
      </div>
      {none}
    </div>
  );
}
