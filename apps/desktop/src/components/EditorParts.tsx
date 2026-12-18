import type { ReactNode } from "react";
import { Stack, Text, UnstyledButton } from "@mantine/core";
import { Input } from "./Input";
import themeClasses from "../theme.module.css";
import styles from "./EditorParts.module.css";

/** A small muted label over an editor setting. */
export function SettingLabel({ htmlFor, children }: { htmlFor?: string; children: ReactNode }) {
  return (
    <Text component={htmlFor ? "label" : "span"} htmlFor={htmlFor} className={themeClasses.settingLabel}>
      {children}
    </Text>
  );
}

export function Setting({ label, htmlFor, children }: { label: string; htmlFor?: string; children: ReactNode }) {
  return (
    <Stack gap="sm">
      <SettingLabel htmlFor={htmlFor}>{label}</SettingLabel>
      {children}
    </Stack>
  );
}

/** A package's title and version, side by side. */
export function PackageDetails({ idPrefix, title, version, onTitle, onVersion }: { idPrefix: string; title: string; version: string; onTitle: (title: string) => void; onVersion: (version: string) => void }) {
  return (
    <div className={styles.details}>
      <SettingLabel htmlFor={`${idPrefix}-title`}>Title</SettingLabel>
      <SettingLabel htmlFor={`${idPrefix}-version`}>Version</SettingLabel>
      <Input id={`${idPrefix}-title`} type="text" variant="compact" value={title} onChange={(e) => onTitle(e.target.value)} />
      <Input id={`${idPrefix}-version`} type="text" variant="code" value={version} spellCheck={false} onChange={(e) => onVersion(e.target.value)} />
    </div>
  );
}

/** Small mono text beside a card's title. */
export function CardNote({ children }: { children: ReactNode }) {
  return <span className={styles.note}>{children}</span>;
}

/** One of a few labelled choices in a row of equal buttons, the chosen one outlined. */
export function ChoiceGrid<T>({ label, choices, chosen, onChoose }: { label: string; choices: { key: string; value: T; name: string; detail: string }[]; chosen: string; onChoose: (value: T) => void }) {
  return (
    <div role="group" aria-label={label} className={styles.choices} style={{ gridTemplateColumns: `repeat(${choices.length}, minmax(0, 1fr))` }}>
      {choices.map((c) => (
        <UnstyledButton key={c.key} className={styles.choice} aria-pressed={c.key === chosen} onClick={() => onChoose(c.value)}>
          <span className={styles.choiceName}>{c.name}</span>
          <span className={styles.choiceDetail}>{c.detail}</span>
        </UnstyledButton>
      ))}
    </div>
  );
}

export const editorClass = { grow: styles.grow, codeSide: styles.codeSide, previewSide: styles.previewSide, columns: styles.columns, topColumns: styles.topColumns, aside: styles.aside, source: styles.source, wallpaperStage: styles.wallpaperStage, outlinedBox: styles.outlinedBox, failed: styles.failed, previewStrip: styles.previewStrip };

/** The small mono note beside a card's title, saying where its values come from. */
export function CardSideNote({ children }: { children: ReactNode }) {
  return (
    <Text span ff="monospace" fz="xs" c="dimmed">
      {children}
    </Text>
  );
}
