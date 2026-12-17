import { useState } from "react";
import { Link, useParams } from "react-router";
import { KeyFace } from "../components/KeyFace";
import { Problem } from "../components/Problem";
import { itemsOf, keysLabel, useFaces, useKeySets, whatKeyDoes } from "../keyLayers";
import { describeLibraryError } from "../library";
import pageStyles from "../components/Page.module.css";
import styles from "./KeyLibrary.module.css";

/** Every key of one key set, with what it shows and what pressing it does. */
export function KeySetPage() {
  const { id = "" } = useParams();
  const listed = useKeySets();
  const sets = itemsOf(listed);
  const faceOf = useFaces(sets);
  const [query, setQuery] = useState("");
  const set = sets.find((s) => s.id === id);
  if (listed.state === "failed") return <Problem>{describeLibraryError(listed.error)}</Problem>;
  if (!set) return listed.state === "ready" ? <Problem>{describeLibraryError({ kind: "not_found", id })}</Problem> : null;

  const q = query.trim().toLowerCase();
  const shown = set.keys.filter((k) => !q || k.title.toLowerCase().includes(q));

  return (
    <div className={pageStyles.page}>
      <Link className={styles.backTo} to="/key-sets">
        <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M9 2L4 7l5 5" />
        </svg>
        Key sets
      </Link>
      <header className={styles.header}>
        <h1 className={styles.title}>{set.title}</h1>
        {set.built_in && <span className={styles.builtInLarge}>Built in</span>}
        <span className={styles.keyCount}>{keysLabel(set.keys.length)}</span>
        <div className={styles.spacer} />
        <input type="search" className={styles.search} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${set.keys.length} keys`} aria-label="Search keys" />
        {!set.built_in && (
          <Link className={styles.editCode} to={`/key-sets/${set.id}`}>
            Edit code
          </Link>
        )}
      </header>
      {set.problem && <Problem>{set.problem}</Problem>}
      <div className={styles.keyGrid}>
        {shown.map((key) => {
          const face = faceOf(set.id, key.id);
          return (
            <div key={key.id} className={styles.keyRow}>
              <span title={key.title} className={styles.bigFace} data-drawn={face?.kind === "drawn" || undefined}>
                <KeyFace face={face} title={key.title} icon="46%" />
              </span>
              <div className={styles.keyText}>
                <span className={styles.keyTitle}>{key.title}</span>
                <span className={styles.keyWhat}>{whatKeyDoes(set, key)}</span>
              </div>
            </div>
          );
        })}
      </div>
      {q && shown.length === 0 && <p className={styles.none}>No keys match “{query}”</p>}
    </div>
  );
}
