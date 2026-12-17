import { Link } from "react-router";
import type { Face } from "../keyLayers";
import { KeyFace } from "./KeyFace";
import styles from "./KeyFaceTile.module.css";

/** One key's face as a square tile, as the key set pages show them. */
export function KeyFaceTile({ face, title, size = "small" }: { face: Face | null; title: string; size?: "small" | "big" }) {
  return (
    <span title={title} className={styles.tile} data-size={size} data-drawn={face?.kind === "drawn" || undefined}>
      <KeyFace face={face} title={title} icon="46%" />
    </span>
  );
}

/** The dashed tile that stands for the keys a card leaves out. */
export function MoreKeysTile({ to, hidden, total }: { to: string; hidden: number; total: number }) {
  return (
    <Link className={styles.more} to={to} aria-label={`Show all ${total} keys`}>
      +{hidden}
    </Link>
  );
}

export function BuiltInPill({ size = "small" }: { size?: "small" | "big" }) {
  return (
    <span className={styles.pill} data-size={size}>
      Built in
    </span>
  );
}
