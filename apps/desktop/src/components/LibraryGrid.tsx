import type { ReactNode } from "react";
import { GridHoverPlay, useHoverPlay } from "./hoverPlay";
import styles from "./LibraryGrid.module.css";
import { PlainButton, Text } from "../ui";
import type { LibraryError, UnreadablePackage } from "../bindings";
import { type Listed } from "../library";
import { describeLibraryError, describeUnreadable } from "../libraryErrors";
import { Problem } from "./Problem";

/** Cards in as many columns of at least `minColWidth` as fit. One of them plays at a time. */
export function LibraryGrid({ minColWidth = 260, children }: { minColWidth?: number; children: ReactNode }) {
  return (
    <GridHoverPlay value={useHoverPlay()}>
      <div className="grid gap-lg" style={{ gridTemplateColumns: `repeat(auto-fill, minmax(min(${minColWidth}px, 100%), 1fr))` }}>
        {children}
      </div>
    </GridHoverPlay>
  );
}

/** The dashed tile after the cards that makes a new one. */
export function NewTile({ label, tall = false, onClick }: { label: string; tall?: boolean; onClick: () => void }) {
  return (
    <PlainButton className={styles.newTile} data-tall={tall || undefined} onClick={onClick}>
      <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2">
        <path d="M14 6v16M6 14h16" />
      </svg>
      {label}
    </PlainButton>
  );
}

export function NoMatch({ children }: { children: ReactNode }) {
  return <Text tone="muted">{children}</Text>;
}

/** Card pictures: a strip of keys, or the panel at 16:9. */
export const previewClass = { strip: styles.strip, panel: styles.panel };

/** Why a library page couldn't list, why its last action failed, and each package it couldn't read. */
export function LibraryProblems({ library, problem }: { library: Listed<{ unreadable: UnreadablePackage[] }>; problem: LibraryError | null }) {
  return (
    <>
      {library.state === "failed" && <Problem>{describeLibraryError(library.error)}</Problem>}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {library.state === "ready" && library.unreadable.map((unreadable) => <Problem key={unreadable.id}>{describeUnreadable(unreadable)}</Problem>)}
    </>
  );
}
