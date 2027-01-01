import { crashLine, incompatibleLabel, useIncompatible, type Triable } from "../incompatible";
import { classes, Tooltip } from "../ui";
import { WarningIcon } from "./PreviewBadge";
import badgeStyles from "./PreviewBadge.module.css";
import styles from "./Incompatible.module.css";
import { t } from "../texts";

/** A warning sign with why on hover, if `pkg` is incompatible. `badge`: over a card's picture, rather than in a line of text. */
export function IncompatibleSign({ pkg, badge = false, size = 16 }: { pkg: Triable | undefined; badge?: boolean; size?: number }) {
  const blocked = useIncompatible(pkg);
  if (!blocked) return null;
  const label = incompatibleLabel(blocked);
  return (
    <Tooltip label={label} align="end">
      <span className={classes(badge ? badgeStyles.problem : styles.sign)} role="img" aria-label={t("library.incompatible")} aria-description={label}>
        <WarningIcon size={size} />
      </span>
    </Tooltip>
  );
}

/** Why `pkg` isn't run any more, at the top of its editor. */
export function IncompatibleNote({ pkg }: { pkg: Triable }) {
  const blocked = useIncompatible(pkg);
  if (!blocked) return null;
  return (
    <div role="alert" className={styles.note}>
      <div className={styles.why}>{incompatibleLabel(blocked)}</div>
      <div className={styles.error}>{crashLine(blocked.error)}</div>
    </div>
  );
}
