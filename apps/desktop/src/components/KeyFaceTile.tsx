import { Link } from "react-router";
import type { Face } from "../keyLayers";
import { KeyFace } from "./KeyFace";
import styles from "./KeyFaceTile.module.css";
import { t } from "../texts";

/** One key's face as a square tile, as the key set pages show them. */
export function KeyFaceTile({ face, title, size = "small" }: { face: Face | null; title: string; size?: "small" | "big" }) {
  return (
    <span title={title} className={styles.tile} data-size={size} data-drawn={face ? true : undefined}>
      <KeyFace face={face} title={title} />
    </span>
  );
}

/** The dashed tile that stands for the keys a card leaves out; with `to`, it opens them all. */
export function MoreKeysTile({ to, hidden, total }: { to?: string; hidden: number; total: number }) {
  if (!to) return <span className={styles.more}>{`+${hidden}`}</span>;
  return (
    <Link className={styles.more} to={to} aria-label={t("keySets.showAllKeys", { total })}>
      {`+${hidden}`}
    </Link>
  );
}
