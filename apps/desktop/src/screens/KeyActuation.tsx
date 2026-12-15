import { useEffect, useState } from "react";
import { commands, type KeyTravel as Key, type PanelLayout, type PanelRect, type TravelRead } from "../bindings";
import { Button } from "../components/Button";
import { classes } from "../components/classes";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { describeKeyboardError } from "../keyboard";
import { heightOf, NO_HISTORY, nextHistories, scaleOf, tracePoints, type KeyHistory } from "../keyTravel";
import styles from "./KeyActuation.module.css";

/** The pause between one read finishing and the next starting. */
const READ_GAP_MS = 30;
const TRACE_WIDTH = 800;
const TRACE_HEIGHT = 200;
const LOWEST_ACTUATION = 200;
const DEEPEST_ACTUATION = 1200;

type Reading = { read: TravelRead | null; histories: KeyHistory[]; problem: string | null };

/** Reads key travel one read after another while `on`. */
function useReading(on: boolean): Reading {
  const [reading, setReading] = useState<Reading>({ read: null, histories: [], problem: null });
  useEffect(() => {
    if (!on) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const readOnce = async () => {
      const result = await commands.keyTravel();
      if (stopped) return;
      setReading((before) =>
        result.status === "error"
          ? { ...before, problem: describeKeyboardError(result.error) }
          : {
              read: result.data,
              histories: result.data.state === "keys" ? nextHistories(before.histories, result.data.keys) : before.histories,
              problem: null,
            },
      );
      timer = setTimeout(() => void readOnce(), READ_GAP_MS);
    };
    void readOnce();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [on]);
  return reading;
}

type Box = { left: number; top: number; width: number; height: number };

function boxOf(rect: PanelRect): Box {
  return { left: rect.x ?? 0, top: rect.y ?? 0, width: rect.w ?? 0, height: rect.h ?? 0 };
}

function percentOf(value: number, scale: number): string {
  return `${Math.min(100, (value / scale) * 100)}%`;
}

function KeyMap({ layout, keys, scale, selected, onPick }: { layout: PanelLayout; keys: Key[]; scale: number; selected: number; onPick: (key: number) => void }) {
  const boxes = layout.keys.map(boxOf);
  const left = Math.min(...boxes.map((b) => b.left));
  const top = Math.min(...boxes.map((b) => b.top));
  const width = Math.max(...boxes.map((b) => b.left + b.width)) - left;
  const height = Math.max(...boxes.map((b) => b.top + b.height)) - top;
  return (
    <section aria-label="Keys" className={styles.card}>
      <div className={styles.map} style={{ aspectRatio: `${width} / ${height}` }}>
        {boxes.map((box, i) => {
          const key = keys[i];
          const label = layout.labels[i] || "Space";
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
      <div className={styles.legend}>
        <span className={styles.legendItem}>
          <span className={styles.swatch} />
          Travel
        </span>
        <span className={styles.legendItem}>
          <span className={styles.swatch} data-pressed />
          Pressed
        </span>
        <span className={styles.legendItem}>
          <span className={styles.line} />
          Actuation point
        </span>
        <span className={styles.legendItem}>
          <span className={styles.line} data-set />
          Set here
        </span>
      </div>
    </section>
  );
}

/** A typed or dragged point, until it's sent. */
type Draft = number | null;

function ActuationControl({ index, keyNow }: { index: number; keyNow: Key }) {
  const [draft, setDraft] = useState<Draft>(null);
  const [typed, setTyped] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const shown = draft ?? keyNow.actuation;
  const send = async (to: number | null) => {
    const result = await commands.setKeyActuation(index, to);
    setProblem(result.status === "error" ? describeKeyboardError(result.error) : null);
    setDraft(null);
  };
  const sendDraft = () => {
    if (draft !== null && draft !== keyNow.actuation) void send(draft);
    else setDraft(null);
  };
  const sendTyped = () => {
    if (typed === null) return;
    const value = Number(typed);
    setTyped(null);
    if (!Number.isInteger(value) || value < LOWEST_ACTUATION || value > DEEPEST_ACTUATION) {
      setProblem(`Use a whole number from ${LOWEST_ACTUATION} to ${DEEPEST_ACTUATION}.`);
      return;
    }
    if (value !== keyNow.actuation) void send(value);
  };
  return (
    <>
      <div className={styles.control}>
        <label htmlFor="actuation" className={styles.controlName}>
          Actuation point
        </label>
        <input
          id="actuation"
          type="range"
          min={LOWEST_ACTUATION}
          max={DEEPEST_ACTUATION}
          step={10}
          value={shown}
          className={styles.slider}
          onChange={(e) => setDraft(Number(e.target.value))}
          onPointerUp={sendDraft}
          onKeyUp={sendDraft}
        />
        <input
          type="number"
          aria-label="Actuation point"
          min={LOWEST_ACTUATION}
          max={DEEPEST_ACTUATION}
          value={typed ?? String(shown)}
          className={styles.number}
          data-set={keyNow.overridden || undefined}
          onChange={(e) => setTyped(e.target.value)}
          onBlur={sendTyped}
          onKeyDown={(e) => {
            if (e.key === "Enter") sendTyped();
          }}
        />
        <span className={styles.keymap}>Keymap {keyNow.keymap_actuation}</span>
        <Button className={styles.reset} disabled={!keyNow.overridden} onClick={() => void send(null)}>
          Reset
        </Button>
      </div>
      {problem && <Problem>{problem}</Problem>}
    </>
  );
}

function releaseStat(key: Key): [string, string] {
  return key.release.kind === "at" ? ["Release point", String(key.release.travel)] : ["Releases after rising", String(key.release.distance)];
}

function Selected({ index, label, keyNow, history, scale }: { index: number; label: string; keyNow: Key; history: KeyHistory; scale: number }) {
  const short = history.highest > 0 && history.highest < keyNow.actuation;
  const stats: [string, string, string?][] = [
    ["Travel", String(keyNow.travel)],
    ["Actuation point", String(keyNow.actuation), keyNow.overridden ? styles.set : undefined],
    releaseStat(keyNow),
    ["Last peak", history.lastPeak === null ? "-" : String(history.lastPeak)],
    ["Highest", history.highest > 0 ? String(history.highest) : "-", short ? styles.short : undefined],
    ["State", keyNow.pressed ? "Pressed" : "Up", keyNow.pressed ? styles.pressed : styles.up],
  ];
  return (
    <section aria-label="Selected key" className={styles.detail}>
      <div className={styles.stats}>
        <h2 className={styles.keyName}>{label}</h2>
        {stats.map(([name, value, tone]) => (
          <div key={name} className={styles.stat}>
            <span className={styles.statName}>{name}</span>
            <span className={classes(styles.statValue, tone)}>{value}</span>
          </div>
        ))}
      </div>
      <ActuationControl key={index} index={index} keyNow={keyNow} />
      <svg viewBox={`0 0 ${TRACE_WIDTH} ${TRACE_HEIGHT}`} preserveAspectRatio="none" role="img" aria-label={`Travel of ${label} over the last 4 seconds`} className={styles.trace}>
        <line x1="0" x2={TRACE_WIDTH} y1={heightOf(keyNow.actuation, scale, TRACE_HEIGHT)} y2={heightOf(keyNow.actuation, scale, TRACE_HEIGHT)} className={styles.actuationLine} />
        {keyNow.release.kind === "at" && (
          <line x1="0" x2={TRACE_WIDTH} y1={heightOf(keyNow.release.travel, scale, TRACE_HEIGHT)} y2={heightOf(keyNow.release.travel, scale, TRACE_HEIGHT)} className={styles.releaseLine} />
        )}
        <polyline points={tracePoints(history.trace, scale, TRACE_WIDTH, TRACE_HEIGHT)} className={styles.travelLine} />
      </svg>
      <div className={styles.legend}>
        <span>Last 4 seconds</span>
        <span className={styles.legendItem}>
          <span className={styles.dashed} />
          Actuation point
        </span>
        {keyNow.release.kind === "at" && (
          <span className={styles.legendItem}>
            <span className={styles.dotted} />
            Release point
          </span>
        )}
      </div>
    </section>
  );
}

/** Starts on L, the key this view was made to look into. */
function firstKey(layout: PanelLayout): number {
  return Math.max(0, layout.labels.indexOf("L"));
}

export function KeyActuation() {
  const [paused, setPaused] = useState(false);
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  const { read, histories, problem } = useReading(!paused);
  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);
  const selected = picked ?? (layout ? firstKey(layout) : 0);
  const keys = read?.state === "keys" ? read.keys : [];
  const scale = scaleOf(histories);
  const keyNow = keys[selected];
  return (
    <div className={styles.page}>
      <PageHeader
        title="Key actuation"
        back={{ to: "/keyboard", label: "Keyboard" }}
        actions={
          <div className={styles.actions}>
            {read?.state === "keys" && <span className={styles.mode}>Actuation mode {read.actuation_mode}</span>}
            <Button className={styles.pause} onClick={() => setPaused(!paused)}>
              {paused ? "Resume" : "Pause"}
            </Button>
          </div>
        }
      />
      {problem && <Problem>{problem}</Problem>}
      {read?.state === "not_reported" && <div className={styles.hint}>The key scanner's firmware ({read.firmware}) doesn't report key travel.</div>}
      {layout && read?.state === "keys" && (
        <>
          <KeyMap layout={layout} keys={keys} scale={scale} selected={selected} onPick={setPicked} />
          {keyNow && <Selected index={selected} label={layout.labels[selected] || "Space"} keyNow={keyNow} history={histories[selected] ?? NO_HISTORY} scale={scale} />}
        </>
      )}
    </div>
  );
}
