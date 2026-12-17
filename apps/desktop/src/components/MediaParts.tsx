import { Fragment, type ReactNode } from "react";
import { ActionIcon, Group, Progress, SimpleGrid, Text } from "@mantine/core";
import styles from "./MediaParts.module.css";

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
export function TrackBar({ fraction, color = "var(--accent)", className }: { fraction: number; color?: string; className?: string }) {
  return <Progress value={fraction * 100} size={6} radius="xs" color={color} bg="var(--line)" className={className} transitionDuration={0} />;
}

export function ConvertingOverlay({ fraction, percent }: { fraction: number; percent: string | null }) {
  return (
    <div className={styles.converting}>
      <Text fw={600} fz={15}>
        Converting
      </Text>
      <TrackBar fraction={fraction} color="var(--ok)" className={styles.bar} />
      {percent && (
        <Text ff="monospace" fz={13} c="dimmed">
          {percent}
        </Text>
      )}
    </div>
  );
}

export function PlayButton({ playing, disabled, onClick }: { playing: boolean; disabled: boolean; onClick: () => void }) {
  return (
    <ActionIcon variant="default" size={44} radius="lg" aria-label={playing ? "Pause" : "Play"} disabled={disabled} onClick={onClick}>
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
    </ActionIcon>
  );
}

/** A file's path, with the button that picks another. */
export function PathRow({ path, children }: { path?: string; children: ReactNode }) {
  return (
    <Group gap={10} wrap="nowrap">
      <Text flex={1} miw={0} ff="monospace" fz={13} style={{ overflowWrap: "anywhere" }}>
        {path}
      </Text>
      {children}
    </Group>
  );
}

/** A file's facts as label and value pairs; the last is where it came from, written as a path. */
export function FactGrid({ facts, from }: { facts: [string, ReactNode][]; from: string }) {
  return (
    <SimpleGrid cols={2} spacing={16} verticalSpacing={6} fz={13} style={{ gridTemplateColumns: "max-content minmax(0, 1fr)" }}>
      {facts.map(([label, value]) => (
        <Fragment key={label}>
          <Text span fz={13} c="dimmed">
            {label}
          </Text>
          <span>{value}</span>
        </Fragment>
      ))}
      <Text span fz={13} c="dimmed">
        From
      </Text>
      <FromPath from={from} />
    </SimpleGrid>
  );
}

export function FromPath({ from }: { from: string }) {
  return (
    <Text span ff="monospace" fz={13} style={{ overflowWrap: "anywhere" }}>
      {from}
    </Text>
  );
}
