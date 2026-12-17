import type { PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { Box, Text, UnstyledButton } from "@mantine/core";
import { Link } from "react-router";
import type { Face } from "../keyLayers";
import { KeyFace } from "./KeyFace";
import styles from "./LayerEditorParts.module.css";

export const layerClass = { savedQuiet: styles.savedQuiet, fit: styles.fit, sets: styles.sets, setList: styles.setList, setRows: styles.setRows, addSet: styles.addSet, palette: styles.palette, picture: styles.picture };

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
        <Text span fz={12} c="var(--faint)">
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
export function KeyChip({ title, setName, face, held, prevents, onGrab }: { title: string; setName: string; face: Face | null; held: boolean; prevents: boolean; onGrab: (e: ReactPointerEvent) => void }) {
  return (
    <UnstyledButton className={styles.chip} data-held={held || undefined} aria-label={`Drag ${title} onto a key`} onPointerDown={onGrab}>
      <KeyIcon face={face} title={title} />
      <Box flex={1} miw={0} lh={1.2}>
        <Text inherit truncate>
          {title}
        </Text>
        <Text fz={11} c="var(--faint)">
          {setName}
        </Text>
      </Box>
      {prevents && <span className={styles.prevents} title="Prevents the key's default action" />}
    </UnstyledButton>
  );
}

/** What follows the pointer while a key is dragged. */
export function DragGhost({ x, y, children }: { x: number; y: number; children: ReactNode }) {
  return (
    <div className={styles.ghost} style={{ left: x, top: y }} aria-hidden="true">
      {children}
    </div>
  );
}
