import type { ReactNode } from "react";
import { SimpleGrid, Text, UnstyledButton } from "@mantine/core";
import styles from "./LibraryGrid.module.css";

/** Cards in as many columns of at least `minColWidth` as fit. */
export function LibraryGrid({ minColWidth = 260, children }: { minColWidth?: number; children: ReactNode }) {
  return (
    <SimpleGrid minColWidth={minColWidth} spacing={14}>
      {children}
    </SimpleGrid>
  );
}

/** The dashed tile after the cards that makes a new one. */
export function NewTile({ label, tall = false, onClick }: { label: string; tall?: boolean; onClick: () => void }) {
  return (
    <UnstyledButton className={styles.newTile} data-tall={tall || undefined} onClick={onClick}>
      <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2">
        <path d="M14 6v16M6 14h16" />
      </svg>
      {label}
    </UnstyledButton>
  );
}

export function NoMatch({ children }: { children: ReactNode }) {
  return <Text c="dimmed">{children}</Text>;
}

/** Card pictures: a strip of keys, or the panel at 16:9. */
export const previewClass = { strip: styles.strip, panel: styles.panel };
