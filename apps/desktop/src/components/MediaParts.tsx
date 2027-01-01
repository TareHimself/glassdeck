import { Fragment, type ReactNode } from "react";
import styles from "./MediaParts.module.css";
import { IconButton, Inline, Progress, Text } from "../ui";
import { t } from "../texts";

/** The framed 16:9 area a video or picture plays in. */
export function MediaStage({ tone = "stage", children }: { tone?: "stage" | "sunken"; children: ReactNode }) {
  return (
    <div className={styles.stage} data-tone={tone}>
      {children}
    </div>
  );
}

export const mediaClass = { fill: styles.fill, thumb: styles.thumb, keyOutline: styles.keyOutline, areaOutline: styles.areaOutline };

/** A thin bar showing how far along something is, from 0 to 1. */
export function TrackBar({ fraction, label, tone = "accent", className }: { fraction: number; label: string; tone?: "accent" | "ok"; className?: string }) {
  return <Progress fraction={fraction} label={label} tone={tone} className={className} />;
}

export function ConvertingOverlay({ fraction, percent }: { fraction: number; percent: string | null }) {
  return (
    <div className={styles.converting}>
      <Text weight="semibold" size="lg">
        {t("common.converting")}
      </Text>
      <TrackBar fraction={fraction} label={t("common.converting")} tone="ok" className={styles.bar} />
      {percent && (
        <Text mono size="sm" tone="muted">
          {percent}
        </Text>
      )}
    </div>
  );
}

export function PlayButton({ playing, disabled, onClick }: { playing: boolean; disabled: boolean; onClick: () => void }) {
  return (
    <IconButton look="secondary" size="md" aria-label={playing ? t("common.pause") : t("common.play")} disabled={disabled} onClick={onClick}>
      {playing ? (
        <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="currentColor">
          <rect x="3" y="2" width="3.5" height="12" rx="1" />
          <rect x="9.5" y="2" width="3.5" height="12" rx="1" />
        </svg>
      ) : (
        <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="currentColor">
          <path d="M4 2.5v11l9-5.5z" />
        </svg>
      )}
    </IconButton>
  );
}

/** A file's path, with the button that picks another. */
export function PathRow({ path, children }: { path?: string; children: ReactNode }) {
  return (
    <Inline gap="md">
      <Text mono size="sm" className="flex-1 min-w-0" style={{ overflowWrap: "anywhere" }}>
        {path}
      </Text>
      {children}
    </Inline>
  );
}

/** A file's facts as label and value pairs; the last is where it came from, written as a path. */
export function FactGrid({ facts, from }: { facts: [string, ReactNode][]; from: string }) {
  return (
    <div className="grid gap-x-lg gap-y-sm text-sm" style={{ gridTemplateColumns: "max-content minmax(0, 1fr)" }}>
      {facts.map(([label, value]) => (
        <Fragment key={label}>
          <Text as="span" size="sm" tone="muted">
            {label}
          </Text>
          <span>{value}</span>
        </Fragment>
      ))}
      <Text as="span" size="sm" tone="muted">
        {t("media.from")}
      </Text>
      <FromPath from={from} />
    </div>
  );
}

function FromPath({ from }: { from: string }) {
  return (
    <Text as="span" mono size="sm" style={{ overflowWrap: "anywhere" }}>
      {from}
    </Text>
  );
}
