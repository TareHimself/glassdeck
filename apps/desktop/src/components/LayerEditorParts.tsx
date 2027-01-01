import { DragOverlay, useDraggable } from "@dnd-kit/core";
import type { ReactNode } from "react";
import type { Face } from "../keyLayers";
import { KeyFace } from "./KeyFace";
import { centerOnPointer } from "./Drag";
import styles from "./LayerEditorParts.module.css";
import { Inline, PlainButton, PlainLink, Text } from "../ui";
import { t } from "../texts";

export const layerClass = { fit: styles.fit, sets: styles.sets, setList: styles.setList, setRows: styles.setRows, addSet: styles.addSet, palette: styles.palette, setSettings: styles.setSettings };

const GEAR =
  "M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6z M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z";

/** Whether a set row's settings are open, when the set has any. */
export type Settings = { open: boolean; onToggle: () => void };

/** A set's own options in this layer, shown in place of the palette. */
export function SetSettings({ name, onDone, children }: { name: string; onDone: () => void; children: ReactNode }) {
  return (
    <div className={styles.setSettings}>
      <Inline gap="sm">
        <Text as="span" size="sm" weight="semibold" className="flex-1">
          {t("layerEditor.settings", { name })}
        </Text>
        <PlainButton className={styles.settingsDone} onClick={onDone}>
          {t("common.done")}
        </PlainButton>
      </Inline>
      {children}
    </div>
  );
}

export function LayerBack({ to, label }: { to: string; label: string }) {
  return (
    <PlainLink className={styles.back} to={to}>
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
        <path d="M10 3L5 8l5 5" />
      </svg>
      {label}
    </PlainLink>
  );
}

export function LayerName({ value, onChange }: { value: string; onChange: (name: string) => void }) {
  return <input className={styles.name} value={value} onChange={(e) => onChange(e.target.value)} aria-label={t("layerEditor.layerName")} />;
}

/** A key's face in a framed square: small in the palette, big for the picked key. */
export function KeyIcon({ face, title, size = "small" }: { face: Face | null; title: string; size?: "small" | "big" }) {
  return (
    <span className={styles.icon} data-size={size}>
      <KeyFace face={face} title={title} />
    </span>
  );
}

/** One key set in the layer's list, to show only its keys or take it out. */
export function SetRow({ name, count, on, onPick, settings, onRemove }: { name: string; count: number; on: boolean; onPick: () => void; settings: Settings | null; onRemove: (() => void) | null }) {
  return (
    <div className={styles.setRow} data-on={on || undefined}>
      <PlainButton className={styles.setPick} aria-pressed={on} onClick={onPick}>
        <Text as="span" inherit truncate className="flex-1 min-w-0">
          {name}
        </Text>
        <Text as="span" size="xs" tone="faint">
          {count}
        </Text>
      </PlainButton>
      {settings && (
        <PlainButton className={styles.setGear} aria-label={t("layerEditor.settings", { name })} aria-pressed={settings.open} onClick={settings.onToggle}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d={GEAR} />
          </svg>
        </PlainButton>
      )}
      {onRemove && (
        <PlainButton className={styles.setRemove} aria-label={t("layerEditor.takeOut", { name })} onClick={onRemove}>
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
            <path d="M6 6l12 12M18 6L6 18" />
          </svg>
        </PlainButton>
      )}
    </div>
  );
}

/** A palette key as dnd-kit carries it. */
export type ChipData = { set: string; key: string };

/** A key in the palette, dragged onto the keyboard to place it. */
export function KeyChip({ chip, title, setName, face, prevents, disabled }: { chip: ChipData; title: string; setName: string; face: Face | null; prevents: boolean; disabled: boolean }) {
  const { setNodeRef, listeners, attributes, isDragging } = useDraggable({ id: `${chip.set}/${chip.key}`, disabled, data: { ...chip, name: title } });
  return (
    <PlainButton className={styles.chip} ref={setNodeRef} data-held={isDragging || undefined} {...attributes} {...listeners} disabled={disabled} aria-label={t("layerEditor.dragOntoAKey", { title })}>
      <KeyIcon face={face} title={title} />
      <div className={styles.chipText}>
        <Text inherit truncate>
          {title}
        </Text>
        <Text size="xs" tone="faint">
          {setName}
        </Text>
      </div>
      {prevents && <span className={styles.prevents} title={t("layerEditor.preventsDefault")} />}
    </PlainButton>
  );
}

/** What follows the pointer, centred on it, while a key is dragged. */
export function DragGhost({ children }: { children: ReactNode }) {
  return (
    <DragOverlay dropAnimation={null} modifiers={[centerOnPointer]} className={styles.ghostHolder}>
      {children && (
        <div className={styles.ghost} aria-hidden="true">
          {children}
        </div>
      )}
    </DragOverlay>
  );
}
