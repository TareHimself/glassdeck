import type { LiveStatus } from "../previews";
import styles from "./PreviewBadge.module.css";
import { t } from "../texts";

export function WarningIcon({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M8 1.5l7 12.5H1z" fill="currentColor" />
      <path d="M8 6v4M8 12v.01" stroke="var(--mark, var(--bg))" strokeWidth="1.6" strokeLinecap="round" />
    </svg>
  );
}

/** What a broken preview or thumbnail shows: a warning sign, with the reason on hover. */
export function PreviewProblem({ reason, label = t("editor.previewFailed"), className }: { reason: string; label?: string; className?: string }) {
  return (
    <span className={className ?? styles.problem} role="img" aria-label={label} title={reason}>
      <WarningIcon />
    </span>
  );
}

/**
 * On a hovered card: a spinning arc while its preview starts, then a play mark with a ring pulsing out
 * while it plays, or a warning sign when the package is broken.
 */
export function PreviewBadge({ status }: { status: LiveStatus }) {
  if (status.state === "broken") return <PreviewProblem reason={status.reason} />;
  return status.state === "playing" ? (
    <span className={styles.badge} role="img" aria-label={t("editor.previewing")} title={t("editor.previewing")}>
      <span className={styles.pulse} />
      <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true" fill="currentColor">
        <path d="M3 1.5v9l7.5-4.5z" />
      </svg>
    </span>
  ) : (
    <span className={styles.badge} role="status" aria-label={t("editor.startingThePreview")} title={t("editor.startingThePreview")}>
      <svg className={styles.spinner} width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2">
        <circle cx="11" cy="11" r="9" opacity="0.22" />
        <path d="M11 2a9 9 0 0 1 9 9" strokeLinecap="round" />
      </svg>
    </span>
  );
}
