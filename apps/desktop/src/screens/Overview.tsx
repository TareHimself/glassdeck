import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Link, useLocation } from "react-router";
import {
  BUILT_IN_BACKGROUND,
  BUILT_IN_EFFECT,
  commands,
  EFFECT_SCALE,
  events,
  SMALLEST_WIDGET,
  WIDGET_AREA,
  type BackgroundSummary,
  type EffectSummary,
  type PanelLayout,
  type PanelRect,
  type PreviewRun,
  type ThemeWidget,
  type WidgetSummary,
} from "../bindings";
import { Button } from "../components/Button";
import { BACK_TO_OVERVIEW, PageHeader } from "../components/PageHeader";
import { Select } from "../components/Select";
import { IncompatibleSign } from "../components/Incompatible";
import { BackgroundThumb, StreamLayer } from "../components/Thumbs";
import { Problem } from "../components/Problem";
import { useApplyTheme, useNeedsApplying } from "../applying";
import { setDraft, sameTheme, useSeededDraft } from "../draft";
import { nextPreviewRun } from "../previews";
import { describeError, refreshStreams, shownTheme, themeProblem, useGlassdeckd } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { BUILT_IN, useBuiltInBackground } from "../library";
import { previewedOf, RING_TITLE, useEffectPreview, useEffectStill } from "../effects";
import { pngUrl } from "../previews";
import { overlaps, type Box } from "../widgetArea";
import { BackgroundOptionsDrawer, useBackgroundOptionsSource } from "./BackgroundOptionsDrawer";
import { SelectedWidget } from "./SelectedWidget";
import { GRIP_SIDES, gripsFor, SelectionFrame, type Grip } from "./SelectionFrame";
import { addedWidget } from "./Widgets";
import styles from "./Overview.module.css";

const PANEL = { w: 1920, h: 1080 };

/** What the background card says when the theme names a background that isn't in the library. */
const MISSING_BACKGROUND = "Missing background";
const MISSING_EFFECT = "Missing effect";
const NO_EFFECT = "None";
/** The key effect layer's size, in its own pixels */
const LAYER = { w: PANEL.w * EFFECT_SCALE, h: PANEL.h * EFFECT_SCALE };

function onLayer(rect: { x: number; y: number; w: number; h: number }) {
  const percent = (value: number, of: number) => `${(value / of) * 100}%`;
  return { left: percent(rect.x, LAYER.w), top: percent(rect.y, LAYER.h), width: percent(rect.w, LAYER.w), height: percent(rect.h, LAYER.h) };
}

/** The effect's still in the Key effect card, or nothing for None. */
function EffectThumb({ id }: { id: string }) {
  const still = useEffectStill(id);
  if (still.state !== "ready" || !still.picture) return null;
  return <img className={styles.effectStill} alt="" src={pngUrl(still.picture.png)} />;
}


/** A rectangle on the panel as percentages of the preview, which shows the whole panel. */
function placed(rect: PanelRect) {
  const percent = (value: number | null, of: number) => `${((value ?? 0) / of) * 100}%`;
  return { left: percent(rect.x, PANEL.w), top: percent(rect.y, PANEL.h), width: percent(rect.w, PANEL.w), height: percent(rect.h, PANEL.h) };
}

type Size = { w: number; h: number };

/** How small and large a widget may be made, from its sizing in the library. */
function boundsOf(widget: WidgetSummary | undefined, placedSize: Size): { min: Size; max: Size } {
  const sizing = widget?.sizing;
  switch (sizing?.kind) {
    case "range":
      return { min: sizing.min, max: sizing.max };
    case "any":
      return { min: { w: SMALLEST_WIDGET, h: SMALLEST_WIDGET }, max: WIDGET_AREA };
    default:
      return { min: placedSize, max: placedSize };
  }
}

const whole = Math.round;
const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));

type Drag = { kind: "move" } | { kind: "resize"; grip: Grip };

/** One axis of a resize: the dragged edge moves by delta and the other stays put, within the length bounds and the area. */
function resizedSpan(start: number, length: number, delta: number, side: -1 | 0 | 1, min: number, max: number, room: number): [number, number] {
  if (side === 1) return [start, clamp(whole(length + delta), min, Math.min(max, room - start))];
  if (side === -1) {
    const end = start + length;
    const next = clamp(whole(length - delta), min, Math.min(max, end));
    return [end - next, next];
  }
  return [start, length];
}

/** Where a move or resize by (dx, dy) panel pixels lands: on a whole pixel, inside the area and the widget's bounds. */
function dragged(start: Box, drag: Drag, dx: number, dy: number, bounds: { min: Size; max: Size }): Box {
  if (drag.kind === "move") {
    return { ...start, x: clamp(whole(start.x + dx), 0, WIDGET_AREA.w - start.w), y: clamp(whole(start.y + dy), 0, WIDGET_AREA.h - start.h) };
  }
  const sides = GRIP_SIDES[drag.grip];
  const [x, w] = resizedSpan(start.x, start.w, dx, sides.x, bounds.min.w, bounds.max.w, WIDGET_AREA.w);
  const [y, h] = resizedSpan(start.y, start.h, dy, sides.y, bounds.min.h, bounds.max.h, WIDGET_AREA.h);
  return { ...start, x, y, w, h };
}

/** The toolbar's height, its gap to the widget and a margin: less room than this above a widget puts it below. */
const TOOLBAR_ROOM = 36;

/** An element's laid-out width in screen pixels, and the ref that picks the element. */
function useWidth(): [(element: HTMLElement | null) => void, number] {
  const [element, setElement] = useState<HTMLElement | null>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    if (!element) return;
    const observer = new ResizeObserver((entries) => entries.forEach((entry) => setWidth(entry.contentRect.width)));
    observer.observe(element);
    return () => observer.disconnect();
  }, [element]);
  return [setElement, width];
}

function tileOf(tile: Tile | undefined, title: string) {
  if (tile && "png" in tile) return <img className={styles.tile} alt={title} src={`data:image/png;base64,${tile.png}`} />;
  return <span title={tile?.stopped}>{title}</span>;
}

type Tile = { png: string } | { stopped: string };

/** Every placed widget running at once; each one's latest tile, by its place in the layout. */
function useWidgetTiles(widgets: ThemeWidget[]): Tile[] {
  const [tiles, setTiles] = useState<Tile[]>([]);
  const placedWidgets = useRef(widgets);
  placedWidgets.current = widgets;
  const key = JSON.stringify(widgets.map((w) => [w.package, w.w, w.h, w.options]));
  const run = useRef<PreviewRun | null>(null);

  useEffect(() => {
    const listening = events.layoutUpdate.listen(({ payload }) => {
      if (payload.run !== run.current) return;
      const change = payload.change;
      setTiles((all) => {
        const next = [...all];
        next[change.index] = change.state === "tile" ? { png: change.png } : { stopped: change.reason };
        return next;
      });
    });
    return () => {
      void listening.then((unlisten) => unlisten());
      void commands.stopLayout();
    };
  }, []);

  useEffect(() => {
    setTiles((all) => all.slice(0, widgets.length));
    run.current = nextPreviewRun();
    void commands.previewLayout(
      widgets.map((w) => ({ package: w.package, size: { w: w.w, h: w.h }, values: w.options ?? {} })),
      run.current,
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return tiles;
}

function useLibrary() {
  const [backgrounds, setBackgrounds] = useState<BackgroundSummary[]>([]);
  const [widgets, setWidgets] = useState<WidgetSummary[]>([]);
  const [effects, setEffects] = useState<EffectSummary[]>([]);
  const builtIn = useBuiltInBackground();
  useEffect(() => {
    void commands.listBackgrounds().then((r) => r.status === "ok" && setBackgrounds(r.data.backgrounds));
    void commands.listWidgets().then((r) => r.status === "ok" && setWidgets(r.data.widgets));
    void commands.listEffects().then((r) => r.status === "ok" && setEffects(r.data.effects));
  }, []);
  return { backgrounds: [builtIn, ...backgrounds], widgets, effects };
}

export function Overview() {
  const connection = useGlassdeckd((s) => s.connection);
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const shown = useGlassdeckd(shownTheme);
  const cantShow = useGlassdeckd(themeProblem);
  const draft = useSeededDraft();
  const library = useLibrary();
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const streams = useGlassdeckd((s) => s.streams);
  const [showKeys, setShowKeys] = useState(true);
  const added = addedWidget(useLocation().state);
  const [selected, setSelected] = useState<number | null>(added);
  /** The widget being dragged, where it is now; the draft changes only when the drag ends. */
  const [ghost, setGhost] = useState<{ index: number; box: Box; drag: Drag } | null>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [measurePanel, panelWidth] = useWidth();
  const panelRef = useCallback(
    (element: HTMLDivElement | null) => {
      panel.current = element;
      measurePanel(element);
    },
    [measurePanel],
  );
  const { apply: applyTheme, applying, problem } = useApplyTheme();

  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  const streamStatus = connection.state === "connected" ? connection.status.stream : null;
  useEffect(() => {
    void refreshStreams();
  }, [streamStatus?.playing, streamStatus?.streaming]);

  /** The chosen stream, while it's attached: it overrides the background, on the keyboard and here. */
  const liveStream = draft?.stream && streams.some((s) => s.name === draft.stream) ? draft.stream : null;
  const edited = useMemo(() => !!draft && !!shown && !sameTheme(draft, shown), [draft, shown]);
  const effectId = draft?.effect?.package ?? null;
  const changed = useNeedsApplying(draft ? [draft.background.package, ...(draft.widgets ?? []).map((w) => w.package), ...(effectId ? [effectId] : [])] : []);
  const effectPreview = useEffectPreview(effectId ? previewedOf(effectId) : null, effectId ?? "");
  const pending = !!draft && (cantShow !== null || edited || changed);
  const known = draft ? library.backgrounds.find((b) => b.id === draft.background.package) : undefined;
  const background = known ?? { ...BUILT_IN, id: draft?.background.package ?? BUILT_IN_BACKGROUND, title: MISSING_BACKGROUND };
  const tiles = useWidgetTiles(draft?.widgets ?? []);
  const optionsSource = useBackgroundOptionsSource(background);
  const [optionsOpen, setOptionsOpen] = useState(false);
  useEffect(() => setOptionsOpen(false), [background.id]);

  const apply = async () => {
    if (draft) await applyTheme(draft);
  };

  if (connection.state === "lost") {
    return (
      <div className={styles.page}>
        <PageHeader title="Overview" />
        <Problem>{describeError(connection.error)}</Problem>
      </div>
    );
  }
  if (!draft) return <PageHeader title="Overview" />;

  const titleOf = (id: string) => library.widgets.find((w) => w.id === id)?.title ?? id;
  const savedEffect = effectId ? library.effects.find((e) => e.id === effectId) : undefined;
  const effectTitle = effectId === null ? NO_EFFECT : effectId === BUILT_IN_EFFECT ? RING_TITLE : (savedEffect?.title ?? MISSING_EFFECT);
  const placedWidgets = draft.widgets ?? [];
  const selectedWidget = selected === null ? undefined : placedWidgets[selected];
  const removeWidget = (index: number) => {
    setDraft((d) => ({ ...d, widgets: (d.widgets ?? []).filter((_, i) => i !== index) }));
    setSelected(null);
  };

  const startDrag = (e: ReactPointerEvent, index: number, drag: Drag) => {
    e.stopPropagation();
    e.preventDefault();
    setSelected(index);
    const rect = panel.current?.getBoundingClientRect();
    const widget = placedWidgets[index];
    if (!rect || !widget) return;
    const scale = PANEL.w / rect.width;
    const start: Box = { x: widget.x, y: widget.y, w: widget.w, h: widget.h };
    const bounds = boundsOf(library.widgets.find((w) => w.id === widget.package), start);
    const others = placedWidgets.filter((_, i) => i !== index);
    let last = start;
    setGhost({ index, box: start, drag });
    const move = (m: PointerEvent) => {
      const next = dragged(start, drag, (m.clientX - e.clientX) * scale, (m.clientY - e.clientY) * scale, bounds);
      if (others.some((o) => overlaps(next, o))) return;
      last = next;
      setGhost({ index, box: next, drag });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setGhost(null);
      if (last !== start) setDraft((d) => ({ ...d, widgets: (d.widgets ?? []).map((w, i) => (i === index ? { ...w, ...last } : w)) }));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const area = layout?.widget_area;
  const selectionFrame = (() => {
    if (!area || selected === null || !selectedWidget) return null;
    const box = ghost?.index === selected ? ghost.box : selectedWidget;
    const { min, max } = boundsOf(library.widgets.find((w) => w.id === selectedWidget.package), selectedWidget);
    const topOnScreen = ((area.y ?? 0) + box.y) * (panelWidth / PANEL.w);
    return (
      <SelectionFrame
        style={placed({ x: (area.x ?? 0) + box.x, y: (area.y ?? 0) + box.y, w: box.w, h: box.h })}
        title={titleOf(selectedWidget.package)}
        geometry={`${box.x}, ${box.y} ${box.w}×${box.h}`}
        grips={gripsFor({ w: min.w !== max.w, h: min.h !== max.h })}
        dragging={ghost?.index === selected && ghost.drag.kind === "resize" ? ghost.drag.grip : null}
        toolbarAbove={topOnScreen >= TOOLBAR_ROOM}
        toolbarRight={box.x + box.w / 2 > WIDGET_AREA.w / 2}
        onGrip={(e, grip) => startDrag(e, selected, { kind: "resize", grip })}
        onRemove={() => removeWidget(selected)}
      />
    );
  })();
  const knownStream = !draft.stream || streams.some((s) => s.name === draft.stream);
  /** The chosen stream is attached right now, so the keyboard shows it instead of the background. */
  const live = streams.some((s) => s.name === draft.stream);

  return (
    <div className={styles.page}>
      <PageHeader
        title="Overview"
        actions={
          <>
            <Button onClick={() => setShowKeys(!showKeys)}>{showKeys ? "Hide keys" : "Show keys"}</Button>
            {needsSetup ? (
              <>
                <Link className={styles.setUp} to="/keyboard">
                  Set up the keyboard to apply
                </Link>
                <Button variant="primary" disabled>
                  Apply to keyboard
                </Button>
              </>
            ) : (
              <Button variant={pending ? "primary" : "quiet"} className={pending ? undefined : styles.upToDate} disabled={!pending || applying || updating} onClick={() => void apply()}>
                {pending ? (applying ? "Applying…" : "Apply to keyboard") : "Keyboard up to date"}
              </Button>
            )}
          </>
        }
      />

      {problem ? (
        <Problem>{problem}</Problem>
      ) : (
        cantShow !== null && <Problem>{`The keyboard isn't using this layout, because its saved packages can't be used. Apply it again to replace them. ${cantShow}`}</Problem>
      )}

      <div className={styles.columns}>
        <section aria-label="Keyboard preview" className={styles.preview}>
          <div className={styles.panel} ref={panelRef} onPointerDown={() => setSelected(null)}>
            <BackgroundThumb className={styles.layer} background={background} values={draft.background.options ?? {}} live={!liveStream} />
            {liveStream && <StreamLayer key={liveStream} className={styles.layer} name={liveStream} />}
            {/* Over the background and under the widgets and keys, as on the keyboard */}
            {effectPreview.picture && (
              <img
                className={styles.effect}
                alt=""
                data-layer="key-effect"
                src={pngUrl(effectPreview.picture.png)}
                style={onLayer({ x: effectPreview.picture.x, y: effectPreview.picture.y, w: effectPreview.picture.width, h: effectPreview.picture.height })}
              />
            )}
            {area && <div className={styles.area} style={placed(area)} />}
            {area &&
              placedWidgets.map((widget, i) => {
                const box = ghost?.index === i ? ghost.box : widget;
                return (
                  <div
                    key={i}
                    role="button"
                    tabIndex={0}
                    aria-label={`Select ${titleOf(widget.package)}`}
                    aria-pressed={selected === i}
                    className={styles.widget}
                    style={placed({ x: (area.x ?? 0) + box.x, y: (area.y ?? 0) + box.y, w: box.w, h: box.h })}
                    onPointerDown={(e) => startDrag(e, i, { kind: "move" })}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") setSelected(i);
                      if (e.key === "Delete" || e.key === "Backspace") removeWidget(i);
                    }}
                  >
                    {tileOf(tiles[i], titleOf(widget.package))}
                  </div>
                );
              })}
            {showKeys &&
              layout?.keys.map((key, i) => (
                <button
                  key={i}
                  type="button"
                  className={styles.key}
                  style={placed(key)}
                  aria-label={`Press ${layout.labels[i] || "Space"}`}
                  onPointerDown={(e) => {
                    e.stopPropagation();
                    effectPreview.press(i, true);
                  }}
                  onPointerUp={() => effectPreview.press(i, false)}
                  onPointerLeave={(e) => e.buttons > 0 && effectPreview.press(i, false)}
                >
                  {layout.labels[i]}
                </button>
              ))}
            {selectionFrame}
          </div>
        </section>

        <aside className={styles.aside}>
          {optionsOpen && optionsSource ? (
            <BackgroundOptionsDrawer
              background={background}
              source={optionsSource}
              chosen={draft.background.options ?? {}}
              onChange={(options) => setDraft((d) => ({ ...d, background: { ...d.background, options } }))}
              onClose={() => setOptionsOpen(false)}
            />
          ) : (
            <>
          <section className={styles.card}>
            <div className={styles.cardHead}>
              <h2 className={styles.cardTitle}>Stream</h2>
              <span className={styles.live} data-live={live || undefined} data-hidden={!draft.stream || undefined} aria-hidden={!draft.stream || undefined}>
                Live
              </span>
            </div>
            <Select
              label="Stream"
              mono
              value={draft.stream ?? ""}
              onChange={(stream) => setDraft((d) => ({ ...d, stream: stream || null }))}
              options={[
                { value: "", label: "None" },
                ...(knownStream ? [] : [{ value: draft.stream ?? "", label: draft.stream }]),
                ...streams.map((s) => ({ value: s.name, label: s.name })),
              ]}
            />
          </section>

          <section className={styles.card}>
            <h2 className={styles.cardTitle}>Background</h2>
            <div className={styles.current}>
              <BackgroundThumb className={styles.thumb} background={background} />
              <div className={styles.currentText}>
                <div className={styles.currentTitle}>{background.title}</div>
              </div>
              <IncompatibleSign pkg={background} size={18} />
            </div>
            <div className={styles.twoButtons} data-count={3}>
              <Link className={styles.linkButton} to="/choose/background">
                Change
              </Link>
              {!known || background.id === BUILT_IN_BACKGROUND ? (
                <Button disabled>Edit</Button>
              ) : (
                <Link className={styles.linkButton} to={`/backgrounds/${background.id}`} state={BACK_TO_OVERVIEW}>
                  Edit
                </Link>
              )}
              <Button className={styles.optionsButton} disabled={!optionsSource} onClick={() => setOptionsOpen(true)}>
                Options
              </Button>
            </div>
          </section>

          <section className={styles.card}>
            <h2 className={styles.cardTitle}>Key effect</h2>
            <div className={styles.current}>
              <div className={styles.effectThumb}>{effectId && <EffectThumb id={effectId} />}</div>
              <div className={styles.currentText}>
                <div className={styles.currentTitle}>{effectTitle}</div>
              </div>
              <IncompatibleSign pkg={savedEffect} size={18} />
            </div>
            <div className={styles.twoButtons}>
              <Link className={styles.linkButton} to="/choose/effect">
                Change
              </Link>
              {savedEffect ? (
                <Link className={styles.linkButton} to={`/effects/${savedEffect.id}`} state={BACK_TO_OVERVIEW}>
                  Edit
                </Link>
              ) : (
                <Button disabled>Edit</Button>
              )}
            </div>
          </section>

          <section className={styles.card}>
            <div className={styles.cardHead}>
              <h2 className={styles.cardTitle}>Widgets</h2>
              <Link className={styles.add} aria-label="Add widget" to="/choose/widget">
                <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
                  <path d="M8 3v10M3 8h10" />
                </svg>
              </Link>
            </div>
            <div className={styles.widgetList}>
              {placedWidgets.map((widget, i) => (
                <button key={i} type="button" className={styles.widgetRow} aria-pressed={selected === i} onClick={() => setSelected(i)}>
                  <span className={styles.widgetName}>
                    <span className={styles.widgetTitle}>{titleOf(widget.package)}</span>
                    <IncompatibleSign pkg={library.widgets.find((w) => w.id === widget.package)} />
                  </span>
                  <span className={styles.geometry}>
                    {widget.x}, {widget.y} {widget.w}×{widget.h}
                  </span>
                </button>
              ))}
            </div>
          </section>

          {selected !== null && selectedWidget && (
            <SelectedWidget
              key={`${selected}:${selectedWidget.package}`}
              widget={selectedWidget}
              summary={library.widgets.find((w) => w.id === selectedWidget.package)}
              onOptions={(options) => setDraft((d) => ({ ...d, widgets: (d.widgets ?? []).map((w, i) => (i === selected ? { ...w, options } : w)) }))}
              onRemove={() => removeWidget(selected)}
            />
          )}
            </>
          )}
        </aside>
      </div>

    </div>
  );
}
