import type { ReactNode } from "react";
import type { RowState } from "../keyboard";
import { TrackBar } from "./MediaParts";
import styles from "./RowGroup.module.css";
import { classes, Inline, Stack, Surface, Text, Title } from "../ui";

/** A step's state icon; its bar starts under the title, past the icon and the gap after it */
const STEP_ICON = 24;

/** A labelled card of rows, with lines between them. */
export function RowGroup({ name, label = true, highlight, children, after }: { name: string; label?: boolean; highlight?: boolean; children: ReactNode; after?: ReactNode }) {
  return (
    <Stack as="section" gap="sm" aria-label={name}>
      {label && (
        <Title level={2} className="text-sm font-semibold text-muted pl-lg">
          {name}
        </Title>
      )}
      <Surface className={styles.group} data-highlight={highlight || undefined} style={{ overflow: "hidden" }}>
        {children}
      </Surface>
      {after}
    </Stack>
  );
}

export function Row({ name, icon, detail, problem, light, children }: { name: string; icon?: ReactNode; detail?: ReactNode; problem?: boolean; light?: boolean; children?: ReactNode }) {
  return (
    <Inline gap="md" wrap className={styles.row}>
      {icon}
      <div className="min-w-0" style={{ flex: "1 1 170px" }}>
        <Text weight={light ? "medium" : "semibold"}>{name}</Text>
        {detail && (
          <Text size="sm" role="status" tone={problem ? "danger" : "muted"} style={{ overflowWrap: "anywhere" }}>
            {detail}
          </Text>
        )}
      </div>
      {children && <Inline gap="sm" wrap>{children}</Inline>}
    </Inline>
  );
}

export function RowHint({ children }: { children: ReactNode }) {
  return (
    <Text size="sm" tone="muted" className="pl-lg">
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
      <Inline gap="md">
        <span className="flex flex-none items-center justify-center" style={{ width: STEP_ICON, height: STEP_ICON }} aria-hidden="true">
          <StepIcon state={state} />
        </span>
        <div className="min-w-0" style={{ flex: "1 1 170px" }}>
          <Text weight="semibold">{title}</Text>
          {detail && (
            <Text size="sm" tone="muted" style={{ overflowWrap: "anywhere" }}>
              {detail}
            </Text>
          )}
        </div>
        {amount && (
          <Text mono size="xs" tone="muted">
            {amount}
          </Text>
        )}
      </Inline>
      {percent !== undefined && (
        <div style={{ marginLeft: `calc(${STEP_ICON}px + var(--space-md))` }}>
          <TrackBar fraction={percent / 100} label={title} />
        </div>
      )}
      {children}
    </Stack>
  );
}

/** A box in the warning colours, for what needs the reader before going on. */
export function Notice({ inset, children }: { inset?: boolean; children: ReactNode }) {
  return (
    <Stack className={classes(styles.notice, inset ? "mx-lg mb-lg gap-sm px-lg py-md text-sm" : "gap-md p-lg")}>
      {children}
    </Stack>
  );
}

/** Name and value pairs, one per line. */
export function FactList({ facts }: { facts: [string, string][] }) {
  return (
    <dl className={classes(styles.facts, "m-0 px-lg py-xs text-sm")}>
      {facts.map(([name, value], i) => (
        <Inline gap="lg" justify="between" className="py-sm" key={name} style={{ borderTop: i === 0 ? undefined : "1px solid var(--line)" }}>
          <dt>{name}</dt>
          <dd>{value}</dd>
        </Inline>
      ))}
    </dl>
  );
}
