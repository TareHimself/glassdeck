import type { ReactNode } from "react";
import type { KeyTravel as Key, PanelLayout, PanelRect } from "../bindings";
import { heightOf, tracePoints, type KeyHistory } from "../keyTravel";
import { Card, Inline } from "../ui";
import styles from "./KeyTravel.module.css";
import { t } from "../texts";

const TRACE_WIDTH = 800;
const TRACE_HEIGHT = 200;

function Legend({ children }: { children: ReactNode }) {
  return (
    <Inline gap="lg" wrap className="text-xs text-muted">
      {children}
    </Inline>
  );
}

function LegendItem({ children }: { children: ReactNode }) {
  return <Inline gap="sm" wrap>{children}</Inline>;
}

type Box = { left: number; top: number; width: number; height: number };

function boxOf(rect: PanelRect): Box {
  return { left: rect.x ?? 0, top: rect.y ?? 0, width: rect.w ?? 0, height: rect.h ?? 0 };
}

function percentOf(value: number, scale: number): string {
  return `${Math.min(100, (value / scale) * 100)}%`;
}

export function KeyMap({ layout, keys, scale, selected, onPick }: { layout: PanelLayout; keys: Key[]; scale: number; selected: number; onPick: (key: number) => void }) {
  const boxes = layout.keys.map(boxOf);
  const left = Math.min(...boxes.map((b) => b.left));
  const top = Math.min(...boxes.map((b) => b.top));
  const width = Math.max(...boxes.map((b) => b.left + b.width)) - left;
  const height = Math.max(...boxes.map((b) => b.top + b.height)) - top;
  return (
    <Card label={t("common.keys")}>
      <div className={styles.map} style={{ aspectRatio: `${width} / ${height}` }}>
        {boxes.map((box, i) => {
          const key = keys[i];
          const label = layout.labels[i] || t("common.space");
          return (
            <button
              key={i}
              type="button"
              className={styles.key}
              aria-label={label}
              aria-pressed={selected === i}
              onClick={() => onPick(i)}
              style={{
                left: `${((box.left - left) / width) * 100}%`,
                top: `${((box.top - top) / height) * 100}%`,
                width: `${(box.width / width) * 100}%`,
                height: `${(box.height / height) * 100}%`,
              }}
            >
              {key && (
                <>
                  <span className={styles.fill} data-pressed={key.pressed || undefined} style={{ height: percentOf(key.travel, scale) }} />
                  <span className={styles.actuation} data-set={key.overridden || undefined} style={{ bottom: percentOf(key.actuation, scale) }} />
                </>
              )}
              <span className={styles.keyLabel}>{label}</span>
            </button>
          );
        })}
      </div>
      <Legend>
        <LegendItem>
          <span className={styles.swatch} />
          {t("keyActuation.travel")}
        </LegendItem>
        <LegendItem>
          <span className={styles.swatch} data-pressed />
          {t("keyActuation.pressed")}
        </LegendItem>
        <LegendItem>
          <span className={styles.line} />
          {t("keyActuation.actuationPoint")}
        </LegendItem>
        <LegendItem>
          <span className={styles.line} data-set />
          {t("keyActuation.setHere")}
        </LegendItem>
      </Legend>
    </Card>
  );
}

/** How far one key went down over the last few seconds, against its actuation and release points. */
export function TravelTrace({ label, keyNow, history, scale }: { label: string; keyNow: Key; history: KeyHistory; scale: number }) {
  return (
    <>
      <svg viewBox={`0 0 ${TRACE_WIDTH} ${TRACE_HEIGHT}`} preserveAspectRatio="none" role="img" aria-label={t("keyActuation.travelChart", { label })} className={styles.trace}>
        <line x1="0" x2={TRACE_WIDTH} y1={heightOf(keyNow.actuation, scale, TRACE_HEIGHT)} y2={heightOf(keyNow.actuation, scale, TRACE_HEIGHT)} className={styles.actuationLine} />
        {keyNow.release.kind === "at" && (
          <line x1="0" x2={TRACE_WIDTH} y1={heightOf(keyNow.release.travel, scale, TRACE_HEIGHT)} y2={heightOf(keyNow.release.travel, scale, TRACE_HEIGHT)} className={styles.releaseLine} />
        )}
        <polyline points={tracePoints(history.trace, scale, TRACE_WIDTH, TRACE_HEIGHT)} className={styles.travelLine} />
      </svg>
      <Legend>
        <span>{t("keyActuation.last4Seconds")}</span>
        <LegendItem>
          <span className={styles.dashed} />
          {t("keyActuation.actuationPoint")}
        </LegendItem>
        {keyNow.release.kind === "at" && (
          <LegendItem>
            <span className={styles.dotted} />
            {t("keyActuation.releasePoint")}
          </LegendItem>
        )}
      </Legend>
    </>
  );
}
