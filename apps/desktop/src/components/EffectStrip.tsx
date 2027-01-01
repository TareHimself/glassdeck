import type { KeyboardEvent, ReactNode } from "react";
import { EFFECT_ROOM_AROUND_KEY, type EffectPicture } from "../bindings";
import type { LayerKey, LayerRect } from "../effects";
import { useLatest, type Latest } from "../latest";
import { pngUrl } from "../previews";
import { classes } from "../ui";
import styles from "./EffectStrip.module.css";
import { t } from "../texts";

/** How tall a key is drawn, in CSS pixels; everything else scales with it. */
const KEY_SIZE = 44;

type Props = {
  keys: LayerKey[];
  /** What the effect draws, under the keys */
  picture: EffectPicture | null;
  /** Makes the keys pressable, by click or by typing their letter */
  onKey?: (index: number, down: boolean) => void;
  /** The key whose drawing area is outlined, when the effect draws around it */
  outlined?: LayerKey | null;
  className?: string;
  /** Drawn over the whole strip, such as badges */
  children?: ReactNode;
};

/** A box on the effect layer as CSS pixels from the strip's first key. */
function placed(rect: LayerRect, origin: { x: number; y: number }, scale: number) {
  return { left: (rect.x - origin.x) * scale, top: (rect.y - origin.y) * scale, width: rect.w * scale, height: rect.h * scale };
}

function drawingArea({ rect }: LayerKey): LayerRect {
  const room = rect.h * EFFECT_ROOM_AROUND_KEY;
  return { x: rect.x - room, y: rect.y - room, w: rect.w + 2 * room, h: rect.h + 2 * room };
}

/** An `EffectStrip` following a running preview: each frame draws the strip again, and not the screen around it. */
export function LiveEffectStrip({ picture, ...strip }: Omit<Props, "picture"> & { picture: Latest<EffectPicture | null> }) {
  return <EffectStrip {...strip} picture={useLatest(picture)} />;
}

/** H, J, K and L on the gradient, with a key effect drawn around them as the keyboard would. */
export function EffectStrip({ keys, picture, onKey, outlined = null, className, children }: Props) {
  const first = keys[0];
  if (!first) return <div className={classes(styles.strip, className)}>{children}</div>;
  const scale = KEY_SIZE / first.rect.h;
  const origin = { x: Math.min(...keys.map((k) => k.rect.x)), y: Math.min(...keys.map((k) => k.rect.y)) };
  const right = Math.max(...keys.map((k) => k.rect.x + k.rect.w));
  const bottom = Math.max(...keys.map((k) => k.rect.y + k.rect.h));
  const typed = (e: KeyboardEvent, down: boolean) => {
    const key = keys.find((k) => k.label === e.key.toUpperCase());
    if (!key || !onKey || e.repeat) return;
    e.preventDefault();
    onKey(key.index, down);
  };
  return (
    <div className={classes(styles.strip, className)}>
      <div
        role={onKey ? "group" : undefined}
        aria-label={onKey ? t("common.keys") : undefined}
        aria-hidden={onKey ? undefined : true}
        className={styles.keys}
        style={{ width: (right - origin.x) * scale, height: (bottom - origin.y) * scale }}
        onKeyDown={(e) => typed(e, true)}
        onKeyUp={(e) => typed(e, false)}
      >
        {outlined && <div className={styles.area} style={placed(drawingArea(outlined), origin, scale)} />}
        {picture && <img className={styles.picture} alt="" src={pngUrl(picture.png)} style={placed({ x: picture.x, y: picture.y, w: picture.width, h: picture.height }, origin, scale)} />}
        {keys.map((key) =>
          onKey ? (
            <button
              key={key.index}
              type="button"
              className={styles.key}
              style={placed(key.rect, origin, scale)}
              onPointerDown={() => onKey(key.index, true)}
              onPointerUp={() => onKey(key.index, false)}
              onPointerLeave={(e) => e.buttons > 0 && onKey(key.index, false)}
            >
              {key.label}
            </button>
          ) : (
            <span key={key.index} className={styles.key} style={placed(key.rect, origin, scale)}>
              {key.label}
            </span>
          ),
        )}
      </div>
      {children}
    </div>
  );
}
