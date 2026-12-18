import type { ReactNode } from "react";
import { Box, Group, Paper, Stack, Text, Title } from "@mantine/core";
import type { RowState } from "../keyboard";
import { TrackBar } from "./MediaParts";
import styles from "./RowGroup.module.css";


/** A labelled card of rows, with lines between them. */
export function RowGroup({ name, label = true, highlight, children, after }: { name: string; label?: boolean; highlight?: boolean; children: ReactNode; after?: ReactNode }) {
  return (
    <Stack component="section" aria-label={name} gap="sm">
      {label && (
        <Title order={2} fz="sm" fw={600} c="dimmed" pl="lg">
          {name}
        </Title>
      )}
      <Paper p={0} className={styles.group} data-highlight={highlight || undefined} style={{ overflow: "hidden" }}>
        {children}
      </Paper>
      {after}
    </Stack>
  );
}

export function Row({ name, icon, detail, problem, light, children }: { name: string; icon?: ReactNode; detail?: ReactNode; problem?: boolean; light?: boolean; children?: ReactNode }) {
  return (
    <Group gap="md" className={styles.row}>
      {icon}
      <Box flex="1 1 170px" miw={0}>
        <Text fw={light ? 500 : 600}>{name}</Text>
        {detail && (
          <Text role="status" fz="sm" c={problem ? "var(--danger)" : "dimmed"} style={{ overflowWrap: "anywhere" }}>
            {detail}
          </Text>
        )}
      </Box>
      {children && <Group gap="sm">{children}</Group>}
    </Group>
  );
}

export function RowHint({ children }: { children: ReactNode }) {
  return (
    <Text fz="sm" c="dimmed" pl="lg">
      {children}
    </Text>
  );
}

export function NewIcon() {
  return (
    <span className={styles.newIcon} aria-hidden="true">
      <svg width="18" height="18" viewBox="0 0 18 18" fill="none">
        <path d="M9 14.5v-11M4.5 8L9 3.5 13.5 8" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </span>
  );
}

function StepIcon({ state }: { state: RowState }) {
  switch (state) {
    case "done":
      return (
        <svg width="22" height="22" viewBox="0 0 22 22" fill="none">
          <circle cx="11" cy="11" r="10" fill="var(--ok-disc)" />
          <path d="M6.5 11.2l3 3 6-6.4" stroke="var(--ok)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "running":
      return (
        <svg className={styles.spin} width="20" height="20" viewBox="0 0 20 20" fill="none">
          <circle cx="10" cy="10" r="8" stroke="var(--line-strong)" strokeWidth="2.4" />
          <path d="M10 2a8 8 0 0 1 8 8" stroke="var(--accent)" strokeWidth="2.4" strokeLinecap="round" />
        </svg>
      );
    case "waiting":
    case "failed":
      return (
        <svg width="22" height="22" viewBox="0 0 22 22" fill="none">
          <circle cx="11" cy="11" r="10" fill={state === "waiting" ? "var(--warn-disc)" : "var(--danger-disc)"} />
          <path d="M11 6.5v6M11 15.5v.2" stroke={state === "waiting" ? "var(--attention)" : "var(--danger)"} strokeWidth="2.2" strokeLinecap="round" />
        </svg>
      );
    case "pending":
      return (
        <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
          <circle cx="10" cy="10" r="8" stroke="var(--line-strong)" strokeWidth="2" />
        </svg>
      );
  }
}

/** One step of a longer job: its state, what it's doing, and how far along it is. */
export function Step({ title, state, detail, amount, percent, children }: { title: string; state: RowState; detail: string | null; amount?: string; percent?: number; children?: ReactNode }) {
  return (
    <Stack gap="md" className={styles.row}>
      <Group gap="md" wrap="nowrap">
        <Group w={24} h={24} justify="center" style={{ flex: "none" }} aria-hidden="true">
          <StepIcon state={state} />
        </Group>
        <Box flex="1 1 170px" miw={0}>
          <Text fw={600}>{title}</Text>
          {detail && (
            <Text fz="sm" c="dimmed" style={{ overflowWrap: "anywhere" }}>
              {detail}
            </Text>
          )}
        </Box>
        {amount && (
          <Text ff="monospace" fz="xs" c="dimmed">
            {amount}
          </Text>
        )}
      </Group>
      {percent !== undefined && (
        <Box ml={36} role="progressbar" aria-label={title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
          <TrackBar fraction={percent / 100} />
        </Box>
      )}
      {children}
    </Stack>
  );
}

/** A box in the warning colours, for what needs the reader before going on. */
export function Notice({ inset, children }: { inset?: boolean; children: ReactNode }) {
  return (
    <Stack gap={inset ? 6 : 10} p={inset ? "12px 14px" : 14} mx={inset ? 16 : 0} mb={inset ? 14 : 0} fz={inset ? 13 : undefined} className={styles.notice}>
      {children}
    </Stack>
  );
}

/** Name and value pairs, one per line. */
export function FactList({ facts }: { facts: [string, string][] }) {
  return (
    <Box component="dl" m={0} px="lg" py="xs" fz="sm" className={styles.facts}>
      {facts.map(([name, value], i) => (
        <Group key={name} justify="space-between" gap="lg" py="sm" wrap="nowrap" style={{ borderTop: i === 0 ? undefined : "1px solid var(--line)" }}>
          <dt>{name}</dt>
          <dd>{value}</dd>
        </Group>
      ))}
    </Box>
  );
}
