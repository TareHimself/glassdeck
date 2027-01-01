import type { ReactNode } from "react";
import { Inline, Input } from "../ui";
import styles from "./SearchRow.module.css";
import { t } from "../texts";

/** A library page's search, with its filters beside it. */
export function SearchRow({ label, query, onQuery, children }: { label: string; query: string; onQuery: (query: string) => void; children?: ReactNode }) {
  return (
    <Inline gap="md" wrap>
      <Input type="search" variant="search" className={styles.search} placeholder={t("common.search")} aria-label={label} value={query} onChange={(e) => onQuery(e.target.value)} />
      {children}
    </Inline>
  );
}
