import type { CSSProperties, PointerEvent as ReactPointerEvent } from "react";
import { GRIP_SIDES, type Grip } from "../placement";
import styles from "./SelectionFrame.module.css";
import { PlainButton } from "../ui";
import { t } from "../texts";

const GRIPS = Object.keys(GRIP_SIDES) as Grip[];

/** The grips a widget gets: an edge's where that side's length can change, a corner's where both can. */
export function gripsFor(canChange: { w: boolean; h: boolean }): Grip[] {
  return GRIPS.filter((grip) => (GRIP_SIDES[grip].x === 0 || canChange.w) && (GRIP_SIDES[grip].y === 0 || canChange.h));
}

/** The selected widget's handles and toolbar, over the preview so the panel's edge and the keys never hide them. */
export function SelectionFrame(props: {
  style: CSSProperties;
  title: string;
  geometry: string;
  grips: Grip[];
  dragging: Grip | null;
  toolbarAbove: boolean;
  toolbarRight: boolean;
  onMove: (e: ReactPointerEvent) => void;
  onGrip: (e: ReactPointerEvent, grip: Grip) => void;
  onRemove: () => void;
}) {
  return (
    <div className={styles.frame} style={props.style} data-selection-frame onPointerDown={props.onMove}>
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
        <PlainButton className={styles.remove} aria-label={t("overview.remove", { title: props.title })} onClick={props.onRemove}>
          <svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true">
            <path d="M2.5 4h9M5.5 4V2.5h3V4M3.8 4l.6 7.5h5.2l.6-7.5" />
          </svg>
        </PlainButton>
      </div>
    </div>
  );
}
