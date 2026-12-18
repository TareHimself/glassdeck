import { DragOverlay, useDraggable } from "@dnd-kit/core";
import type { ReactNode } from "react";
import { Box, Text, UnstyledButton } from "@mantine/core";
import { Link } from "react-router";
import type { Face } from "../keyLayers";
import { KeyFace } from "./KeyFace";
import { centerOnPointer } from "./Drag";
import styles from "./LayerEditorParts.module.css";

export const layerClass = { fit: styles.fit, sets: styles.sets, setList: styles.setList, setRows: styles.setRows, addSet: styles.addSet, palette: styles.palette, picture: styles.picture };

export function LayerBack({ to, label }: { to: string; label: string }) {
  return (
    <UnstyledButton component={Link} to={to} className={styles.back}>
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
        <path d="M10 3L5 8l5 5" />
      </svg>
      {label}
    </UnstyledButton>
  );
}

export function LayerName({ value, onChange }: { value: string; onChange: (name: string) => void }) {
  return <Box component="input" className={styles.name} value={value} onChange={(e) => onChange(e.target.value)} aria-label="Layer name" />;
}

/** A key's face in a framed square: small in the palette, big for the picked key. */
export function KeyIcon({ face, title, size = "small" }: { face: Face | null; title: string; size?: "small" | "big" }) {
  return (
    <span className={styles.icon} data-size={size}>
      <KeyFace face={face} title={title} icon={size === "big" ? "20px" : "16px"} />
    </span>
  );
}

/** One key set in the layer's list, to show only its keys or take it out. */
export function SetRow({ name, count, on, onPick, onRemove }: { name: string; count: number; on: boolean; onPick: () => void; onRemove: (() => void) | null }) {
  return (
    <div className={styles.setRow} data-on={on || undefined}>
      <UnstyledButton className={styles.setPick} aria-pressed={on} onClick={onPick}>
        <Text span inherit flex={1} miw={0} truncate>
          {name}
        </Text>
        <Text span fz="xs" c="var(--faint)">
          {count}
        </Text>
      </UnstyledButton>
      {onRemove && (
        <UnstyledButton className={styles.setRemove} aria-label={`Take ${name} out of this layer`} onClick={onRemove}>
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
            <path d="M6 6l12 12M18 6L6 18" />
          </svg>
        </UnstyledButton>
      )}
    </div>
  );
}

/** A key in the palette, dragged onto the keyboard to place it. */
/** A palette key as dnd-kit carries it. */
export type ChipData = { set: string; key: string };

export function KeyChip({ chip, title, setName, face, prevents }: { chip: ChipData; title: string; setName: string; face: Face | null; prevents: boolean }) {
  const { setNodeRef, listeners, attributes, isDragging } = useDraggable({ id: `${chip.set}/${chip.key}`, data: { ...chip, name: title } });
  return (
    <UnstyledButton ref={setNodeRef} className={styles.chip} data-held={isDragging || undefined} {...attributes} {...listeners} aria-label={`Drag ${title} onto a key`}>
      <KeyIcon face={face} title={title} />
      <Box flex={1} miw={0} lh={1.2}>
        <Text inherit truncate>
          {title}
        </Text>
        <Text fz="xs" c="var(--faint)">
          {setName}
        </Text>
      </Box>
      {prevents && <span className={styles.prevents} title="Prevents the key's default action" />}
    </UnstyledButton>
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
