import type { BackgroundKind } from "../bindings";
import { convertedPercent, type Converting } from "../conversions";
import styles from "./BackgroundBadges.module.css";

/** Over a converting video's picture: how far it is. */
export function ConvertingCover({ converting }: { converting: Converting }) {
  const percent = convertedPercent(converting);
  return (
    <div className={styles.converting} role="status">
      <span className={styles.convertingLabel}>{percent ? `Converting ${percent}` : "Converting"}</span>
      <div className={styles.bar}>
        <div className={styles.barFill} style={{ width: `${(converting.fraction ?? 0) * 100}%` }} />
      </div>
    </div>
  );
}

/** A background's kind, and whether it's in use, at the top left of its picture. */
export function BackgroundBadges({ kind, name, inUse }: { kind: BackgroundKind; name: string; inUse: string | null }) {
  return (
    <div className={styles.badges}>
      <span className={styles.kind} data-kind={kind}>
        {name}
      </span>
      {inUse && <span className={styles.inUse}>{inUse}</span>}
    </div>
  );
}
