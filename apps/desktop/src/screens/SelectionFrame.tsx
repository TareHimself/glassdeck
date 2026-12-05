import type { CSSProperties, PointerEvent as ReactPointerEvent } from "react";
import styles from "./SelectionFrame.module.css";

/** A handle on the selected widget: a corner or the middle of an edge, by compass point. */
export type Grip = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";

type Side = -1 | 0 | 1;

/** Which edge each grip drags on each axis: -1 the left or top, 1 the right or bottom, 0 neither. */
export const GRIP_SIDES: Record<Grip, { x: Side; y: Side }> = {
  nw: { x: -1, y: -1 },
  n: { x: 0, y: -1 },
  ne: { x: 1, y: -1 },
  e: { x: 1, y: 0 },
  se: { x: 1, y: 1 },
  s: { x: 0, y: 1 },
  sw: { x: -1, y: 1 },
  w: { x: -1, y: 0 },
};

const GRIPS = Object.keys(GRIP_SIDES) as Grip[];

/** The grips a widget gets: an edge's where that side's length can change, a corner's where both can. */
export function gripsFor(canChange: { w: boolean; h: boolean }): Grip[] {
  return GRIPS.filter((grip) => (GRIP_SIDES[grip].x === 0 || canChange.w) && (GRIP_SIDES[grip].y === 0 || canChange.h));
}

export function SelectionFrame(props: {
  style: CSSProperties;
  title: string;
  geometry: string;
  grips: Grip[];
  dragging: Grip | null;
  toolbarAbove: boolean;
  toolbarRight: boolean;
  onGrip: (e: ReactPointerEvent, grip: Grip) => void;
  onRemove: () => void;
}) {
  return (
    <div className={styles.frame} style={props.style}>
      {props.grips.map((grip) => (
        <span
          key={grip}
          className={styles.grip}
          data-grip={grip}
          data-active={grip === props.dragging || undefined}
          aria-hidden="true"
          onPointerDown={(e) => props.onGrip(e, grip)}
        />
      ))}
      <div
        className={styles.toolbar}
        data-above={props.toolbarAbove || undefined}
        data-right={props.toolbarRight || undefined}
        onPointerDown={(e) => e.stopPropagation()}
      >
        <span className={styles.geometry}>{props.geometry}</span>
        <span className={styles.divider} />
        <button type="button" className={styles.remove} aria-label={`Remove ${props.title}`} onClick={props.onRemove}>
          <svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true">
            <path d="M2.5 4h9M5.5 4V2.5h3V4M3.8 4l.6 7.5h5.2l.6-7.5" />
          </svg>
        </button>
      </div>
    </div>
  );
}
