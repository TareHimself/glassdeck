import { useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from "react";
import { Dialog, DialogTrigger, Popover, Pressable, Slider, SliderThumb, SliderTrack } from "react-aria-components";
import { fromHsva, parseColor, toHsva, type Hsva } from "../color";
import styles from "./colorField.module.css";
import { OVERLAY_OFFSET } from "./overlay";
import { t } from "../texts";

const clamp = (value: number) => Math.min(1, Math.max(0, value));
const percentOf = (alpha: number) => Math.round(alpha * 100);

/** `#rgb` or `#rrggbb`, with or without its #, as `#rrggbb`; opacity has its own box. */
function parseOpaque(text: string): string | null {
  const digits = text.trim().replace(/^#/, "");
  return digits.length === 8 ? null : (parseColor(`#${digits}`)?.slice(0, 7) ?? null);
}

/** 0 to 100, with or without its %. */
function parsePercent(text: string): number | null {
  const percent = /^\s*(\d{1,3})\s*%?\s*$/.exec(text)?.[1];
  return percent !== undefined && Number(percent) <= 100 ? Number(percent) : null;
}

/** A text box that changes the value whenever what's typed is one, and goes back to the value when left. */
function TypedValue<T>({ label, shown, parse, onChange, className }: { label: string; shown: string; parse: (text: string) => T | null; onChange: (value: T) => void; className?: string }) {
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <input
      type="text"
      aria-label={label}
      className={className}
      spellCheck={false}
      value={typed ?? shown}
      onChange={(e) => {
        setTyped(e.target.value);
        const value = parse(e.target.value);
        if (value !== null) onChange(value);
      }}
      onBlur={() => setTyped(null)}
    />
  );
}

/** Saturation across and brightness up, by dragging or the arrow keys (Shift for bigger steps). */
function Shades({ color, onChange }: { color: Hsva; onChange: (color: Hsva) => void }) {
  const pick = (e: PointerEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    onChange({ ...color, s: clamp((e.clientX - box.left) / box.width), v: clamp(1 - (e.clientY - box.top) / box.height) });
  };
  const step = (e: KeyboardEvent) => {
    const by = e.shiftKey ? 0.1 : 0.01;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowDown: [0, -by], ArrowUp: [0, by] };
    const move = moves[e.key];
    if (!move) return;
    e.preventDefault();
    onChange({ ...color, s: clamp(color.s + move[0]), v: clamp(color.v + move[1]) });
  };
  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label={t("color.saturationAndBrightness")}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percentOf(color.s)}
      aria-valuetext={t("color.shade", { saturation: percentOf(color.s), brightness: percentOf(color.v) })}
      className={styles.shades}
      onKeyDown={step}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        pick(e);
      }}
      onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && pick(e)}
    >
      <span className={styles.knob} style={{ left: `${color.s * 100}%`, top: `${(1 - color.v) * 100}%` }} />
    </div>
  );
}

function Track({ label, className, value, max, unit, onChange }: { label: string; className?: string; value: number; max: number; unit: "degree" | "percent"; onChange: (value: number) => void }) {
  return (
    <Slider aria-label={label} className={styles.slider} minValue={0} maxValue={max} step={1} value={value} onChange={onChange} formatOptions={{ style: "unit", unit, unitDisplay: "narrow" }}>
      <SliderTrack className={styles.rail}>
        <span className={styles.track}>
          <span className={className} />
        </span>
        <SliderThumb className={styles.thumb} data-track={label} />
      </SliderTrack>
    </Slider>
  );
}

/**
 * A colour, and the picker it opens. `value` is `#rrggbbaa`. Without `alpha` there's no opacity to
 * pick, and a colour keeps what it has.
 */
const PICKED_FROM_NONE = "#ffffffff";

/** `value` null shows "None", and picking starts from white. */
export function ColorField({ id, value: chosen, alpha, onChange }: { id: string; value: string | null; alpha: boolean; onChange: (value: string) => void }) {
  const value = chosen ?? PICKED_FROM_NONE;
  // The hue and saturation aren't in the value of a grey, so what was picked is used while it still makes the value
  const [picked, setPicked] = useState(() => toHsva(value));
  const color = fromHsva(picked) === value ? picked : toHsva(value);
  const opaque = value.slice(0, 7);
  const percent = percentOf(color.a);
  const pick = (next: Hsva) => {
    setPicked(next);
    onChange(fromHsva(next));
  };
  return (
    <DialogTrigger>
      <Pressable>
        <button type="button" id={id} className={styles.field}>
          <span className={styles.chip}>
            <span style={{ background: chosen ?? "transparent" }} />
          </span>
          <span className={styles.code}>{chosen === null ? t("common.none") : opaque}</span>
          {chosen !== null && percent < 100 && <span className={styles.percent}>{percent}%</span>}
        </button>
      </Pressable>
      <Popover placement="bottom end" offset={OVERLAY_OFFSET} containerPadding={8} className={styles.popover}>
        <Dialog aria-label={t("color.colour")} className={styles.picker} style={{ "--hue": `hsl(${color.h} 100% 50%)`, "--opaque": opaque } as CSSProperties}>
          <Shades color={color} onChange={pick} />
          <Track label={t("color.hue")} className={styles.hues} value={Math.round(color.h)} max={359} unit="degree" onChange={(h) => pick({ ...color, h })} />
          {alpha && <Track label={t("color.opacity")} className={styles.opacities} value={percent} max={100} unit="percent" onChange={(p) => pick({ ...color, a: p / 100 })} />}
          <div className={styles.typed}>
            <TypedValue label={t("color.hex")} shown={opaque} parse={parseOpaque} onChange={(hex) => onChange(`${hex}${value.slice(7)}`)} />
            {alpha && <TypedValue label={t("color.opacityPercent")} className={styles.typedPercent} shown={`${percent}%`} parse={parsePercent} onChange={(p) => pick({ ...color, a: p / 100 })} />}
          </div>
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}
