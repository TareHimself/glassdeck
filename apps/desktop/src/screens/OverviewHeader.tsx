import type { ReactNode } from "react";
import { NavLink } from "react-router";
import styles from "./OverviewHeader.module.css";

export const KEY_LAYERS_PATH = "/key-layers";

/** The Overview's title, its Layout and Key layers tabs, and the tab's actions at the end. */
export function OverviewHeader({ actions }: { actions?: ReactNode }) {
  return (
    <header className={styles.header}>
      <h1 className={styles.title}>Overview</h1>
      <nav aria-label="Overview" className={styles.tabs}>
        <NavLink className={styles.tab} to="/" end>
          Layout
        </NavLink>
        <NavLink className={styles.tab} to={KEY_LAYERS_PATH}>
          Key layers
        </NavLink>
      </nav>
      <div className={styles.spacer} />
      {actions}
    </header>
  );
}
