import type { ReactNode } from "react";
import type { LibraryError } from "../bindings";
import { describeLibraryError } from "../libraryErrors";
import type { AskedAboutDisk } from "../savingOver";
import { Button, Input, PlainButton, SettingLabel, Stack, Text } from "../ui";
import { ChangedOnDisk } from "./ChangedOnDisk";
import { PageHeader, type Back } from "./PageHeader";
import pageStyles from "./Page.module.css";
import { Problem } from "./Problem";
import styles from "./EditorParts.module.css";
import { t } from "../texts";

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
      <SettingLabel htmlFor={`${idPrefix}-title`}>{t("common.title")}</SettingLabel>
      <SettingLabel htmlFor={`${idPrefix}-version`}>{t("common.version")}</SettingLabel>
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
        <PlainButton className={styles.choice} key={c.key} aria-pressed={c.key === chosen} onClick={() => onChoose(c.value)}>
          <span className={styles.choiceName}>{c.name}</span>
          <span className={styles.choiceDetail}>{c.detail}</span>
        </PlainButton>
      ))}
    </div>
  );
}

export const editorClass = { grow: styles.grow, codeSide: styles.codeSide, previewSide: styles.previewSide, columns: styles.columns, topColumns: styles.topColumns, aside: styles.aside, source: styles.source, wallpaperStage: styles.wallpaperStage, outlinedBox: styles.outlinedBox, failed: styles.failed, previewStrip: styles.previewStrip };

/** The small mono note beside a card's title, saying where its values come from. */
export function CardSideNote({ children }: { children: ReactNode }) {
  return (
    <Text as="span" mono size="xs" tone="muted">
      {children}
    </Text>
  );
}

/** An editor's page before its package has opened, or when it couldn't. */
export function EditorUnopened({ back, loaded }: { back: Back; loaded: { state: "loading" } | { state: "failed"; error: LibraryError } }) {
  return (
    <div className={pageStyles.page}>
      <PageHeader back={back} title="" />
      {loaded.state === "failed" && <Problem>{describeLibraryError(loaded.error)}</Problem>}
    </div>
  );
}

type EditorRun = { loaded: { state: "loading" } | { state: "failed" } | { state: "ready"; summary: { title: string } }; asked: AskedAboutDisk | null; dirty: boolean; runCheck: () => Promise<unknown>; pack: () => Promise<unknown>; save: () => Promise<unknown> };

/** An editor's header buttons. Save is the main one unless `apply`, an Apply button, comes after it. */
export function EditorActions({ editor, pack = true, apply }: { editor: EditorRun; pack?: boolean; apply?: ReactNode }) {
  const saveLook = apply ? undefined : editor.dirty ? "primary" : "saved";
  return (
    <>
      <Button onClick={() => void editor.runCheck()}>{t("editor.check")}</Button>
      {pack && <Button onClick={() => void editor.pack()}>{t("common.packDeck")}</Button>}
      <Button variant={saveLook} onClick={() => void (editor.dirty && editor.save())}>
        {editor.dirty ? t("common.save") : t("common.saved")}
      </Button>
      {apply}
      {editor.loaded.state === "ready" && <ChangedOnDisk title={editor.loaded.summary.title} asked={editor.asked} />}
    </>
  );
}
