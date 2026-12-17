import { useEffect, useState } from "react";
import { Link } from "react-router";
import { commands, type LibraryError, type PanelLayout } from "../bindings";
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

/** The library's key layers: each to edit or delete, and new ones made here. */
export function Layers() {
  const listed = useLayers();
  const sets = itemsOf(useKeySets());
  const faceOf = useFaces(sets);
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [query, setQuery] = useState("");
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const layers = itemsOf(listed);

  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  const remove = async (id: string) => {
    const result = await commands.deleteLayer(id);
    setProblem(result.status === "error" ? result.error : null);
    await reloadLayers();
  };

  const q = query.trim().toLowerCase();
  const shown = layers.filter((l) => !q || l.layer.name.toLowerCase().includes(q));

  return (
    <div className={pageStyles.page}>
      <header className={styles.header}>
        <h1 className={styles.title}>Layers</h1>
        <div className={styles.spacer} />
        <input type="search" className={styles.search} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${layers.length} layers`} aria-label="Search layers" />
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
        {shown.map(({ id, layer }) => {
          const count = Object.keys(layer.slots).length;
          return (
            <article key={id} className={styles.card} aria-label={layer.name}>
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
                <span className={styles.count}>{keysLabel(count)}</span>
                <Link className={styles.edit} to={`/layers/${id}`} aria-label={`Edit ${layer.name}`}>
                  Edit
                </Link>
                <button type="button" className={styles.delete} aria-label={`Delete ${layer.name}`} title="Delete layer" onClick={() => void remove(id)}>
                  <TrashIcon />
                </button>
              </div>
            </article>
          );
        })}
      </div>
      {q && shown.length === 0 && <p className={styles.none}>No layers match “{query}”</p>}
    </div>
  );
}
