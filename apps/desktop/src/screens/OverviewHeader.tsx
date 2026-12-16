import type { ReactNode } from "react";
import { SegmentLinks } from "../components/Segments";
import styles from "./OverviewHeader.module.css";

export const KEY_LAYERS_PATH = "/key-layers";

/** The Overview's title, its Layout and Key layers tabs, and the tab's actions at the end. */
export function OverviewHeader({ actions }: { actions?: ReactNode }) {
  return (
    <header className={styles.header}>
      <h1 className={styles.title}>Overview</h1>
      <SegmentLinks
        label="Overview"
        links={[
          { to: "/", name: "Layout", end: true },
          { to: KEY_LAYERS_PATH, name: "Key layers" },
        ]}
      />
      <div className={styles.spacer} />
      {actions}
    </header>
  );
}
