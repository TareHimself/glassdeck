import { useState } from "react";
import { Link } from "react-router";
import type { KeySetSummary } from "../bindings";
import { Problem } from "../components/Problem";
import { iconOf, itemsOf, keysLabel, useKeySets } from "../keyLayers";
import { describeLibraryError } from "../library";
import { NewKeySetDialog } from "./NewKeySetDialog";
import pageStyles from "../components/Page.module.css";
import styles from "./KeyLibrary.module.css";

const SHOWN_KEYS = 4;

function KeyIcons({ set }: { set: KeySetSummary }) {
  const [all, setAll] = useState(false);
  const hidden = set.keys.length - SHOWN_KEYS;
  return (
    <div className={styles.icons}>
      {(all ? set.keys : set.keys.slice(0, SHOWN_KEYS)).map((key) => {
        const icon = iconOf(set.id, key.id);
        return (
          <span key={key.id} title={key.title} className={styles.icon}>
            {icon ? (
              <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d={icon} />
              </svg>
            ) : (
              key.title
            )}
          </span>
        );
      })}
      {hidden > 0 && (
        <button type="button" className={styles.more} onClick={() => setAll(!all)} aria-expanded={all} aria-label={all ? `Show only ${SHOWN_KEYS} keys` : `Show all ${set.keys.length} keys`}>
          {all ? "Less" : `+${hidden}`}
        </button>
      )}
    </div>
  );
}

/** The key sets: the built-in ones, and the library's, each to edit in the code editor. */
export function KeySets() {
  const listed = useKeySets();
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const sets = itemsOf(listed);
  const q = query.trim().toLowerCase();
  const shown = sets.filter((s) => !q || s.title.toLowerCase().includes(q));

  return (
    <div className={pageStyles.page}>
      <header className={styles.header}>
        <h1 className={styles.title}>Key sets</h1>
        <div className={styles.spacer} />
        <input type="search" className={styles.search} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${sets.length} key sets`} aria-label="Search key sets" />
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
          <article key={set.id} className={styles.card} aria-label={set.title}>
            <KeyIcons set={set} />
            <div className={styles.nameRow}>
              <h2 className={styles.name}>{set.title}</h2>
              {set.built_in && <span className={styles.builtIn}>Built in</span>}
            </div>
            {set.problem && <div className={styles.problem}>{set.problem}</div>}
            <div className={styles.footer}>
              <span className={styles.count}>{keysLabel(set.keys.length)}</span>
              {!set.built_in && (
                <Link className={styles.edit} to={`/key-sets/${set.id}`} aria-label={`Edit ${set.title}`}>
                  Edit
                </Link>
              )}
            </div>
          </article>
        ))}
      </div>
      {q && shown.length === 0 && <p className={styles.none}>No key sets match “{query}”</p>}
      {creating && <NewKeySetDialog onClose={() => setCreating(false)} />}
    </div>
  );
}
