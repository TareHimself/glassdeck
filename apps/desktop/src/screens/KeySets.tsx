import { useState } from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router";
import type { KeySetSummary } from "../bindings";
import { Problem } from "../components/Problem";
import { KeyFace } from "../components/KeyFace";
import { itemsOf, keysLabel, layerDraftOf, useFaces, useKeySets, withLayerDraft, type Face } from "../keyLayers";
import { describeLibraryError } from "../library";
import { NewKeySetDialog } from "./NewKeySetDialog";
import pageStyles from "../components/Page.module.css";
import styles from "./KeyLibrary.module.css";

const SHOWN_KEYS = 4;

function KeyFaces({ set, faceOf }: { set: KeySetSummary; faceOf: (set: string, key: string) => Face | null }) {
  const hidden = set.keys.length - SHOWN_KEYS;
  return (
    <div className={styles.icons}>
      {set.keys.slice(0, SHOWN_KEYS).map((key) => {
        const face = faceOf(set.id, key.id);
        return (
          <span key={key.id} title={key.title} className={styles.icon} data-drawn={face?.kind === "drawn" || undefined}>
            <KeyFace face={face} title={key.title} icon="46%" />
          </span>
        );
      })}
      {hidden > 0 && (
        <Link className={styles.more} to={`/key-sets/${set.id}/keys`} aria-label={`Show all ${set.keys.length} keys`}>
          +{hidden}
        </Link>
      )}
    </div>
  );
}

type CardUse = { kind: "edit" } | { kind: "add"; inLayer: boolean; onAdd: () => void };

function KeySetCard({ set, use, faceOf }: { set: KeySetSummary; use: CardUse; faceOf: (set: string, key: string) => Face | null }) {
  return (
    <article className={styles.card} aria-label={set.title}>
      <KeyFaces set={set} faceOf={faceOf} />
      <div className={styles.nameRow}>
        <h2 className={styles.name}>{set.title}</h2>
        {set.built_in && <span className={styles.builtIn}>Built in</span>}
      </div>
      {set.problem && <div className={styles.problem}>{set.problem}</div>}
      <div className={styles.footer}>
        <span className={styles.count}>{keysLabel(set.keys.length)}</span>
        {use.kind === "edit" && !set.built_in && (
          <Link className={styles.edit} to={`/key-sets/${set.id}`} aria-label={`Edit ${set.title}`}>
            Edit
          </Link>
        )}
        {use.kind === "add" && use.inLayer && <span className={styles.inLayer}>In this layer</span>}
        {use.kind === "add" && !use.inLayer && (
          <button type="button" className={styles.add} onClick={use.onAdd}>
            Add
          </button>
        )}
      </div>
    </article>
  );
}

function useSearch(sets: KeySetSummary[]) {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = sets.filter((s) => !q || s.title.toLowerCase().includes(q));
  const box = <input type="search" className={styles.search} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${sets.length} key sets`} aria-label="Search key sets" />;
  const none = q && shown.length === 0 ? <p className={styles.none}>No key sets match “{query}”</p> : null;
  return { shown, box, none };
}

/** The key sets: the built-in ones, and the library's, each to edit in the code editor. */
export function KeySets() {
  const listed = useKeySets();
  const [creating, setCreating] = useState(false);
  const { shown, box, none } = useSearch(itemsOf(listed));
  const faceOf = useFaces(itemsOf(listed));

  return (
    <div className={pageStyles.page}>
      <header className={styles.header}>
        <h1 className={styles.title}>Key sets</h1>
        <div className={styles.spacer} />
        {box}
        <button type="button" className={styles.new} onClick={() => setCreating(true)}>
          New key set
        </button>
      </header>

      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      {listed.state === "ready" &&
        listed.unreadable.map(({ id, reason }) => (
          <Problem key={id}>
            {id}: {reason}
          </Problem>
        ))}

      <div className={styles.grid} data-small>
        {shown.map((set) => (
          <KeySetCard key={set.id} set={set} use={{ kind: "edit" }} faceOf={faceOf} />
        ))}
      </div>
      {none}
      {creating && <NewKeySetDialog onClose={() => setCreating(false)} />}
    </div>
  );
}

/** The library in select mode, from the layer editor's Add key set: adding one takes it back to the layer with that set. */
export function ChooseKeySet() {
  const location = useLocation();
  const navigate = useNavigate();
  const listed = useKeySets();
  const { shown, box, none } = useSearch(itemsOf(listed));
  const faceOf = useFaces(itemsOf(listed));
  const draft = layerDraftOf(location.state);
  if (!draft) return <Navigate to="/layers" replace />;
  const { layer, editor } = draft;

  const backTo = (next: typeof draft) => void navigate(editor, { state: withLayerDraft(location.state, next) });
  const add = (set: KeySetSummary) => backTo({ ...draft, layer: { ...layer, sets: { ...layer.sets, [set.id]: {} } }, picked: set.id });

  return (
    <div className={pageStyles.page}>
      <header className={styles.header}>
        <div>
          <button type="button" className={styles.backLink} onClick={() => backTo({ ...draft, picked: null })}>
            ← {layer.name}
          </button>
          <h1 className={styles.title}>Add a key set</h1>
        </div>
        <div className={styles.spacer} />
        {box}
      </header>
      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      <div className={styles.grid} data-small>
        {shown.map((set) => (
          <KeySetCard key={set.id} set={set} use={{ kind: "add", inLayer: set.id in layer.sets, onAdd: () => add(set) }} faceOf={faceOf} />
        ))}
      </div>
      {none}
    </div>
  );
}
