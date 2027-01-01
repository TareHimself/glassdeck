import { useDroppable } from "@dnd-kit/core";
import type { CSSProperties, ReactNode } from "react";
import { PANEL_SIZE, type PanelLayout, type PanelRect } from "../bindings";
import type { Face } from "../keyLayers";
import styles from "./KeyPreview.module.css";
import { t } from "../texts";

/** What one key cap shows: its own label, or a placed key's face and title. */
type Cap = { kind: "plain"; dim?: boolean } | { kind: "placed"; face: Face | null; title: string };

export type CapLook = { cap: Cap; border?: string; background?: string; cursor?: string };

/** Where a key sits on the preview, as percentages of the panel. */
export function placedOnPanel(rect: PanelRect): CSSProperties {
  const percent = (value: number | null, of: number) => `${((value ?? 0) / of) * 100}%`;
  return { left: percent(rect.x, PANEL_SIZE.w), top: percent(rect.y, PANEL_SIZE.h), width: percent(rect.w, PANEL_SIZE.w), height: percent(rect.h, PANEL_SIZE.h) };
}

const keyName = (layout: PanelLayout, i: number) => layout.labels[i] || t("common.space");

/** The drop target id of key `i`. */
const keyDropId = (i: number) => `key:${i}`;

/** The panel with each key as a button, drawn as the key layers would show it. */
export function KeyPreview(props: { layout: PanelLayout; label: string; looks: CapLook[]; onPress: (key: number) => void; takesDrop?: (key: number) => boolean; children?: ReactNode }) {
  const { layout } = props;
  return (
    <div className={styles.panel} aria-label={props.label}>
      {props.children}
      <KeyCaps layout={layout} looks={props.looks} onPress={props.onPress} takesDrop={props.takesDrop} />
    </div>
  );
}

type KeyCapsProps = { layout: PanelLayout; looks: CapLook[]; onPress?: (key: number) => void; /** The pointer pressing a key, then letting go of it */ onHold?: (key: number, down: boolean) => void; takesDrop?: (key: number) => boolean };

/** Every key, for a panel that draws its own background. */
export function KeyCaps({ layout, looks, onPress, onHold, takesDrop }: KeyCapsProps) {
  return layout.keys.map((rect, i) => (
    <KeyCap key={i} layout={layout} index={i} rect={rect} look={looks[i] ?? { cap: { kind: "plain" } }} takesDrop={takesDrop?.(i) ?? false} onPress={() => onPress?.(i)} onHold={(down) => onHold?.(i, down)} />
  ));
}

function KeyCap({ layout, index: i, rect, look, takesDrop, onPress, onHold }: { layout: PanelLayout; index: number; rect: PanelRect; look: CapLook; takesDrop: boolean; onPress: () => void; onHold: (down: boolean) => void }) {
  const { setNodeRef } = useDroppable({ id: keyDropId(i), disabled: !takesDrop, data: { key: i, name: keyName(layout, i) } });
  const cap = look.cap;
  return (
    <button
      ref={setNodeRef}
      type="button"
      className={styles.key}
      data-key={i}
      style={{ ...placedOnPanel(rect), border: look.border, background: look.background, cursor: look.cursor }}
      aria-label={cap.kind === "placed" ? `${keyName(layout, i)}, ${cap.title}` : keyName(layout, i)}
      onClick={onPress}
      onPointerDown={(e) => {
        e.stopPropagation();
        onHold(true);
      }}
      onPointerUp={() => onHold(false)}
      onPointerLeave={(e) => e.buttons > 0 && onHold(false)}
    >
      {cap.kind === "placed" && cap.face ? (
        <>
          <img className={styles.drawn} src={cap.face.src} alt="" />
          <span aria-hidden="true" className={styles.corner}>
            {layout.labels[i]}
          </span>
        </>
      ) : cap.kind === "placed" ? (
        <>
          <span aria-hidden="true" className={styles.corner}>
            {layout.labels[i]}
          </span>
          <span className={styles.face}>
            <span className={styles.caption}>{cap.title}</span>
          </span>
        </>
      ) : (
        <span style={{ opacity: cap.dim ? 0.45 : 1 }}>{layout.labels[i]}</span>
      )}
    </button>
  );
}

/** A small, still keyboard: the keys a layer places lit, with their icons. */
export function MiniKeyboard({ layout, placed, label }: { layout: PanelLayout; placed: (key: number) => { face: Face | null; title: string } | null; label: string }) {
  return (
    <div className={styles.mini} aria-label={label}>
      {layout.keys.map((rect, i) => {
        const key = placed(i);
        return (
          <span key={i} title={layout.labels[i]} className={styles.miniKey} data-placed={key ? true : undefined} style={placedOnPanel(rect)}>
            {key?.face && <img className={styles.drawn} src={key.face.src} alt="" />}
          </span>
        );
      })}
    </div>
  );
}
