import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from "react";
import { Link, useLocation } from "react-router";
import {
  BUILT_IN_BACKGROUND,
  BUILT_IN_EFFECT,
  commands,
  EFFECT_SCALE,
  events,
  PANEL_SIZE,
  SMALLEST_WIDGET,
  type BackgroundSummary,
  type EffectPicture,
  type EffectSummary,
  type LibraryError,
  type PanelLayout,
  type PanelRect,
  type PreviewRun,
  type RunsOn,
  type StreamEntry,
  type ThemeWidget,
  type WidgetSummary,
} from "../bindings";
import { Button } from "../components/Button";
import { BACK_TO_OVERVIEW } from "../components/PageHeader";
import { Select } from "../components/Select";
import { Segments } from "../components/Segments";
import { IncompatibleSign } from "../components/Incompatible";
import { BackgroundThumb, StreamLayer } from "../components/Thumbs";
import { Loading } from "../components/Loading";
import { Problem } from "../components/Problem";
import { applyState, useApplyTheme, useNeedsApplying, type ApplyState } from "../applying";
import { setDraft, sameTheme, useSeededDraft } from "../draft";
import { nextPreviewRun } from "../previews";
import { describeError, refreshStreams, shownTheme, themeProblem, useGlassdeckd, type ActiveTheme, type Connection } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { BUILT_IN, describeLibraryError, useBuiltInBackground, type Answer } from "../library";
import { previewedOf, RING_TITLE, useEffectPreview, useEffectStill } from "../effects";
import { pngUrl } from "../previews";
import { Latest, useLatest } from "../latest";
import { dragTo, nudged, snapTargets, wholeArea, type Box, type Drag, type Guide } from "../placement";
import { BackgroundOptionsDrawer, useBackgroundOptionsSource } from "./BackgroundOptionsDrawer";
import { SelectedWidget } from "./SelectedWidget";
import { gripsFor, SelectionFrame } from "./SelectionFrame";
import { addedWidget } from "./Widgets";
import { OverviewHeader } from "./OverviewHeader";
import { useDraftLayers } from "../keyLayers";
import styles from "./Overview.module.css";
import columns from "./OverviewColumns.module.css";


/** What the background card says when the theme names a background that isn't in the library. */
const MISSING_BACKGROUND = "Missing background";
const MISSING_EFFECT = "Missing effect";
const NO_EFFECT = "None";
/** The key effect layer's size, in its own pixels */
const LAYER = { w: PANEL_SIZE.w * EFFECT_SCALE, h: PANEL_SIZE.h * EFFECT_SCALE };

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
  return { left: percent(rect.x, PANEL_SIZE.w), top: percent(rect.y, PANEL_SIZE.h), width: percent(rect.w, PANEL_SIZE.w), height: percent(rect.h, PANEL_SIZE.h) };
}

type Size = { w: number; h: number };

/** How small and large a widget may be made, from its sizing in the library. */
function boundsOf(widget: WidgetSummary | undefined, placedSize: Size): { min: Size; max: Size } {
  const sizing = widget?.sizing;
  switch (sizing?.kind) {
    case "range":
      return { min: sizing.min, max: sizing.max };
    case "any":
      return { min: { w: SMALLEST_WIDGET, h: SMALLEST_WIDGET }, max: PANEL_SIZE };
    default:
      return { min: placedSize, max: placedSize };
  }
}

/** How near, in screen pixels, an edge or centre must come to a line to snap to it. */
const SNAP_DISTANCE = 6;
/** How far Shift+arrow moves the selected widget, in panel pixels; a plain arrow moves 1. */
const BIG_NUDGE = 10;

const ARROWS: Record<string, { dx: number; dy: number }> = {
  ArrowLeft: { dx: -1, dy: 0 },
  ArrowRight: { dx: 1, dy: 0 },
  ArrowUp: { dx: 0, dy: -1 },
  ArrowDown: { dx: 0, dy: 1 },
};

const boxOf = (widget: ThemeWidget): Box => ({ x: widget.x, y: widget.y, w: widget.w, h: widget.h });
const sameBox = (a: Box, b: Box) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

/** Where the keys start: the top of the highest key, on a whole pixel. */
function keysTop(layout: PanelLayout): number {
  return Math.round(Math.min(...layout.keys.map((key) => key.y ?? 0)));
}

/** The guide as a 1 px line on the preview, spanning its two ends. */
function guideStyle(guide: Guide) {
  const percent = (value: number, of: number) => `${(value / of) * 100}%`;
  if (guide.axis === "x") return { left: percent(guide.at, PANEL_SIZE.w), top: percent(guide.from, PANEL_SIZE.h), width: "1px", height: percent(guide.to - guide.from, PANEL_SIZE.h) };
  return { left: percent(guide.from, PANEL_SIZE.w), top: percent(guide.at, PANEL_SIZE.h), width: percent(guide.to - guide.from, PANEL_SIZE.w), height: "1px" };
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

/** The Overview's Apply to keyboard, which sends the draft. */
export function ApplyDraft({ state, updating, onApply }: { state: Exclude<ApplyState, "converting">; updating: boolean; onApply: () => void }) {
  switch (state) {
    case "set up":
      return (
        <>
          <Link className={styles.setUp} to="/keyboard">
            Set up the keyboard to apply
          </Link>
          <Button variant="primary" disabled>
            Apply to keyboard
          </Button>
        </>
      );
    case "up to date":
      return (
        <Button variant="quiet" className={styles.upToDate} disabled>
          Keyboard up to date
        </Button>
      );
    case "applying":
      return (
        <Button variant="primary" disabled>
          Applying…
        </Button>
      );
    case "ready":
      return (
        <Button variant="primary" disabled={updating} onClick={onApply}>
          Apply to keyboard
        </Button>
      );
  }
}

function tileOf(tile: Tile | undefined, title: string) {
  if (tile && "png" in tile) return <img className={styles.tile} alt={title} src={`data:image/png;base64,${tile.png}`} />;
  return <span title={tile?.stopped}>{title}</span>;
}

type Tile = { png: string } | { stopped: string };

/** Each placed widget's latest tile, by its place in the theme's widgets. */
class Tiles {
  private readonly latest: Latest<Tile | undefined>[] = [];

  at(index: number): Latest<Tile | undefined> {
    return (this.latest[index] ??= new Latest<Tile | undefined>(undefined));
  }

  /** Forgets the tiles of widgets past the first `count`. */
  keep(count: number) {
    for (const tile of this.latest.slice(count)) tile.set(undefined);
  }
}

/** One widget's tile: a new frame draws this again, and not the Overview. */
function WidgetTile({ tile, title }: { tile: Latest<Tile | undefined>; title: string }) {
  return tileOf(useLatest(tile), title);
}

/** The key effect's latest frame: a new frame draws this again, and not the Overview. */
function EffectLayer({ picture }: { picture: Latest<EffectPicture | null> }) {
  const shown = useLatest(picture);
  if (!shown) return null;
  return <img className={styles.effect} alt="" data-layer="key-effect" src={pngUrl(shown.png)} style={onLayer({ x: shown.x, y: shown.y, w: shown.width, h: shown.height })} />;
}

/** Every placed widget running at once, and why they couldn't start, if they couldn't. */
function useWidgetTiles(widgets: ThemeWidget[]): { tiles: Tiles; failed: LibraryError | null } {
  const [tiles] = useState(() => new Tiles());
  const [failed, setFailed] = useState<LibraryError | null>(null);
  const key = JSON.stringify(widgets.map((w) => [w.package, w.w, w.h, w.options]));
  const run = useRef<PreviewRun | null>(null);

  useEffect(() => {
    const listening = events.widgetLayerUpdate.listen(({ payload }) => {
      if (payload.run !== run.current) return;
      const change = payload.change;
      tiles.at(change.index).set(change.state === "tile" ? { png: change.png } : { stopped: change.reason });
    });
    return () => {
      void listening.then((unlisten) => unlisten());
      void commands.stopWidgetLayer();
    };
  }, [tiles]);

  useEffect(() => {
    setFailed(null);
    tiles.keep(widgets.length);
    const started = nextPreviewRun();
    run.current = started;
    const placed = widgets.map((w) => ({ package: w.package, size: { w: w.w, h: w.h }, values: w.options ?? {} }));
    void commands.previewWidgetLayer(placed, started).then((result) => {
      if (result.status === "error" && run.current === started) setFailed(result.error);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return { tiles, failed };
}

/** One of the library's lists, as the Overview loads it. */
type Listed<T> = { state: "loading" } | { state: "ready"; items: T[] } | { state: "failed"; error: LibraryError };


function listed<T, L>(answer: Answer<L>, items: (list: L) => T[]): Listed<T> {
  return answer.status === "ok" ? { state: "ready", items: items(answer.data) } : { state: "failed", error: answer.error };
}

const itemsOf = <T,>(list: Listed<T>): T[] => (list.state === "ready" ? list.items : []);

const RUNS_ON: { value: RunsOn; name: ReactNode }[] = [
  {
    value: "keyboard",
    name: (
      <>
        <svg width="18" height="18" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="1.5" y="5" width="19" height="12" rx="2.5" />
          <path d="M5 9h1M8 9h1M11 9h1M14 9h1M17 9h1M7 13h8" />
        </svg>
        Keyboard
      </>
    ),
  },
  {
    value: "host",
    name: (
      <>
        <svg width="18" height="18" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="2" y="3" width="18" height="12" rx="2" />
          <path d="M8 19h6M11 15v4" />
        </svg>
        This device
      </>
    ),
  },
];

function useLibrary() {
  const [backgrounds, setBackgrounds] = useState<Listed<BackgroundSummary>>({ state: "loading" });
  const [widgets, setWidgets] = useState<Listed<WidgetSummary>>({ state: "loading" });
  const [effects, setEffects] = useState<Listed<EffectSummary>>({ state: "loading" });
  const builtIn = useBuiltInBackground();
  useEffect(() => {
    void commands.listBackgrounds().then((r) => setBackgrounds(listed(r, (l) => l.backgrounds)));
    void commands.listWidgets().then((r) => setWidgets(listed(r, (l) => l.widgets)));
    void commands.listEffects().then((r) => setEffects(listed(r, (l) => l.effects)));
  }, []);
  const failures = [backgrounds, widgets, effects].flatMap((list) => (list.state === "failed" ? [describeLibraryError(list.error)] : []));
  return {
    backgrounds: [builtIn, ...itemsOf(backgrounds)],
    widgets: itemsOf(widgets),
    effects: itemsOf(effects),
    /** Whether each list is in, so a package that isn't in it is really missing. */
    read: { backgrounds: backgrounds.state === "ready", effects: effects.state === "ready" },
    problems: [...new Set(failures)],
  };
}

/** The widget being dragged, where it is now; the draft changes only when the drag ends. */
type Ghost = { index: number; box: Box; drag: Drag; guides: Guide[] };

type DragSetup = {
  panel: RefObject<HTMLDivElement | null>;
  layout: PanelLayout | null;
  widgets: ThemeWidget[];
  summaryOf: (id: string) => WidgetSummary | undefined;
  select: (index: number) => void;
};

/** Moving or resizing a placed widget with the pointer, snapping to the widget area, the keys and the other widgets. */
function useWidgetDrag({ panel, layout, widgets, summaryOf, select }: DragSetup) {
  const [ghost, setGhost] = useState<Ghost | null>(null);
  const startDrag = (e: ReactPointerEvent, index: number, drag: Drag) => {
    e.stopPropagation();
    e.preventDefault();
    select(index);
    const rect = panel.current?.getBoundingClientRect();
    const widget = widgets[index];
    if (!rect || !widget || !layout) return;
    const scale = PANEL_SIZE.w / rect.width;
    const start = boxOf(widget);
    const bounds = boundsOf(summaryOf(widget.package), start);
    const others = widgets.filter((_, i) => i !== index).map(boxOf);
    const targets = snapTargets(wholeArea(layout.widget_area), keysTop(layout), others);
    let last = start;
    setGhost({ index, box: start, drag, guides: [] });
    const move = (m: PointerEvent) => {
      const { box, guides } = dragTo(drag, start, last, (m.clientX - e.clientX) * scale, (m.clientY - e.clientY) * scale, bounds, others, targets, SNAP_DISTANCE * scale, m.altKey);
      last = box;
      setGhost({ index, box, drag, guides });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setGhost(null);
      if (!sameBox(last, start)) setDraft((d) => ({ ...d, widgets: (d.widgets ?? []).map((w, i) => (i === index ? { ...w, ...last } : w)) }));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  return { ghost, startDrag };
}

/** Arrow keys move the selected widget while the preview, or nothing, has focus. */
function useArrowNudge(selected: number | null, panel: RefObject<HTMLDivElement | null>) {
  useEffect(() => {
    if (selected === null) return;
    const onKey = (e: KeyboardEvent) => {
      const arrow = ARROWS[e.key];
      const inPreview = e.target === document.body || (e.target instanceof Node && !!panel.current?.parentElement?.contains(e.target));
      if (!arrow || !inPreview) return;
      e.preventDefault();
      const step = e.shiftKey ? BIG_NUDGE : 1;
      setDraft((d) => {
        const widgets = d.widgets ?? [];
        const widget = widgets[selected];
        if (!widget) return d;
        const box = nudged(boxOf(widget), arrow.dx * step, arrow.dy * step, widgets.filter((_, i) => i !== selected).map(boxOf));
        return { ...d, widgets: widgets.map((w, i) => (i === selected ? { ...w, ...box } : w)) };
      });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, panel]);
}

function StreamCard({ chosen, attached, streams }: { chosen: string | null; attached: boolean; streams: StreamEntry[] }) {
  return (
    <section className={styles.card}>
      <div className={styles.cardHead}>
        <h2 className={styles.cardTitle}>Stream</h2>
        <span className={styles.live} data-live={attached || undefined} data-hidden={!chosen || undefined} aria-hidden={!chosen || undefined}>
          Live
        </span>
      </div>
      <Select
        label="Stream"
        mono
        value={chosen ?? ""}
        onChange={(stream) => setDraft((d) => ({ ...d, stream: stream || null }))}
        options={[
          { value: "", label: "None" },
          ...(chosen && !attached ? [{ value: chosen, label: chosen }] : []),
          ...streams.map((s) => ({ value: s.name, label: s.name })),
        ]}
      />
    </section>
  );
}

function BackgroundCard({
  background,
  editable,
  hasOptions,
  onOptions,
  runsOn,
  onRunsOn,
}: {
  background: BackgroundSummary;
  editable: boolean;
  hasOptions: boolean;
  onOptions: () => void;
  /** Where it's drawn, or null when only the keyboard can draw it */
  runsOn: RunsOn | null;
  onRunsOn: (runsOn: RunsOn) => void;
}) {
  return (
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
        {editable ? (
          <Link className={styles.linkButton} to={`/backgrounds/${background.id}`} state={BACK_TO_OVERVIEW}>
            Edit
          </Link>
        ) : (
          <Button disabled>Edit</Button>
        )}
        <Button className={styles.optionsButton} disabled={!hasOptions} onClick={onOptions}>
          Options
        </Button>
      </div>
      {runsOn && <Segments fill label="Runs on" options={RUNS_ON} value={runsOn} onChange={onRunsOn} />}
    </section>
  );
}

function EffectCard({ id, title, saved }: { id: string | null; title: string; saved: EffectSummary | undefined }) {
  return (
    <section className={styles.card}>
      <h2 className={styles.cardTitle}>Key effect</h2>
      <div className={styles.current}>
        <div className={styles.effectThumb}>{id && <EffectThumb id={id} />}</div>
        <div className={styles.currentText}>
          <div className={styles.currentTitle}>{title}</div>
        </div>
        <IncompatibleSign pkg={saved} size={18} />
      </div>
      <div className={styles.twoButtons}>
        <Link className={styles.linkButton} to="/choose/effect">
          Change
        </Link>
        {saved ? (
          <Link className={styles.linkButton} to={`/effects/${saved.id}`} state={BACK_TO_OVERVIEW}>
            Edit
          </Link>
        ) : (
          <Button disabled>Edit</Button>
        )}
      </div>
    </section>
  );
}

type WidgetsCardProps = {
  widgets: ThemeWidget[];
  selected: number | null;
  onSelect: (index: number) => void;
  titleOf: (id: string) => string;
  summaryOf: (id: string) => WidgetSummary | undefined;
};

function WidgetsCard({ widgets, selected, onSelect, titleOf, summaryOf }: WidgetsCardProps) {
  return (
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
        {widgets.map((widget, i) => (
          <button key={i} type="button" className={styles.widgetRow} aria-pressed={selected === i} onClick={() => onSelect(i)}>
            <span className={styles.widgetName}>
              <span className={styles.widgetTitle}>{titleOf(widget.package)}</span>
              <IncompatibleSign pkg={summaryOf(widget.package)} />
            </span>
            <span className={styles.geometry}>
              {widget.x}, {widget.y} {widget.w}×{widget.h}
            </span>
          </button>
        ))}
      </div>
    </section>
  );
}

type FrameProps = {
  index: number;
  widget: ThemeWidget;
  ghost: Ghost | null;
  title: string;
  summary: WidgetSummary | undefined;
  panelWidth: number;
  onDrag: (e: ReactPointerEvent, index: number, drag: Drag) => void;
  onRemove: (index: number) => void;
};

/** The selected widget's frame, with its grips and toolbar, where the widget is now. */
function WidgetFrame({ index, widget, ghost, title, summary, panelWidth, onDrag, onRemove }: FrameProps) {
  const box = ghost?.index === index ? ghost.box : boxOf(widget);
  const { min, max } = boundsOf(summary, widget);
  return (
    <SelectionFrame
      style={placed(box)}
      title={title}
      geometry={`${box.x}, ${box.y} ${box.w}×${box.h}`}
      grips={gripsFor({ w: min.w !== max.w, h: min.h !== max.h })}
      dragging={ghost?.index === index && ghost.drag.kind === "resize" ? ghost.drag.grip : null}
      toolbarAbove={box.y * (panelWidth / PANEL_SIZE.w) >= TOOLBAR_ROOM}
      toolbarRight={box.x + box.w / 2 > PANEL_SIZE.w / 2}
      onMove={(e) => onDrag(e, index, { kind: "move" })}
      onGrip={(e, grip) => onDrag(e, index, { kind: "resize", grip })}
      onRemove={() => onRemove(index)}
    />
  );
}

/** What the Overview waits for before it has a theme to show, or null when it isn't waiting. */
function waitingFor(connection: Connection, theme: ActiveTheme): string | null {
  switch (connection.state) {
    case "starting":
      return "Starting glassdeckd";
    case "connecting":
    case "syncing":
      return "Connecting to glassdeckd";
    case "lost":
      return null;
    case "connected":
      return theme.state === "loading" ? "Loading the theme" : null;
  }
}

export function Overview() {
  const connection = useGlassdeckd((s) => s.connection);
  const active = useGlassdeckd((s) => s.theme);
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
  const placedWidgets = draft?.widgets ?? [];
  const summaryOf = (id: string) => library.widgets.find((w) => w.id === id);
  const { ghost, startDrag } = useWidgetDrag({ panel, layout, widgets: placedWidgets, summaryOf, select: setSelected });
  useArrowNudge(selected, panel);

  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  const streamStatus = connection.state === "connected" ? connection.status.stream : null;
  const streamPlaying = streamStatus && "playing" in streamStatus ? streamStatus.playing : null;
  useEffect(() => {
    void refreshStreams();
  }, [streamStatus === null, streamPlaying, streamStatus?.state === "streaming"]);

  /** The chosen stream is attached right now, so it overrides the background, on the keyboard and here. */
  const attached = !!draft?.stream && streams.some((s) => s.name === draft.stream);
  const liveStream = attached ? draft?.stream : null;
  const edited = useMemo(() => !!draft && !!shown && !sameTheme(draft, shown), [draft, shown]);
  const effectId = draft?.effect?.package ?? null;
  const draftLayers = useDraftLayers(draft);
  const changed = useNeedsApplying(draft ? [draft.background.package, ...placedWidgets.map((w) => w.package), ...(effectId ? [effectId] : []), ...draftLayers.keySets] : []);
  const effectPreview = useEffectPreview(effectId ? previewedOf(effectId) : null, effectId ?? "");
  /** A clicked key goes to the key effect and to a canvas background, as a real press does on the keyboard. */
  const press = (key: number, down: boolean) => {
    effectPreview.press(key, down);
    void commands.pressCanvasKey(key, down);
  };
  const known = draft ? library.backgrounds.find((b) => b.id === draft.background.package) : undefined;
  const backgroundId = draft?.background.package ?? BUILT_IN_BACKGROUND;
  const background = known ?? { ...BUILT_IN, id: backgroundId, title: library.read.backgrounds ? MISSING_BACKGROUND : backgroundId };
  const { tiles, failed: tilesFailed } = useWidgetTiles(placedWidgets);
  const optionsSource = useBackgroundOptionsSource(background);
  const canRunOnHost = known?.kind === "canvas" && known.id !== BUILT_IN_BACKGROUND;
  const [optionsOpen, setOptionsOpen] = useState(false);
  useEffect(() => setOptionsOpen(false), [background.id]);

  const apply = async () => {
    if (draft) await applyTheme(draft);
  };

  if (connection.state === "lost") {
    return (
      <div className={columns.page}>
        <OverviewHeader />
        <Problem>{describeError(connection.error)}</Problem>
      </div>
    );
  }
  if (!draft) {
    const waiting = waitingFor(connection, active);
    return (
      <div className={columns.page}>
        <OverviewHeader />
        {waiting !== null ? (
          <div className={columns.columns}>
            <section aria-label="Keyboard preview" className={columns.preview}>
              <div className={styles.panel}>
                <Loading label={waiting} />
              </div>
            </section>
            <aside className={columns.aside} />
          </div>
        ) : (
          active.state === "failed" && <Problem>{describeError(active.error)}</Problem>
        )}
      </div>
    );
  }

  const titleOf = (id: string) => summaryOf(id)?.title ?? id;
  const savedEffect = effectId ? library.effects.find((e) => e.id === effectId) : undefined;
  const effectTitle = effectId === null ? NO_EFFECT : effectId === BUILT_IN_EFFECT ? RING_TITLE : (savedEffect?.title ?? (library.read.effects ? MISSING_EFFECT : effectId));
  const selectedWidget = selected === null ? undefined : placedWidgets[selected];
  const removeWidget = (index: number) => {
    setDraft((d) => ({ ...d, widgets: (d.widgets ?? []).filter((_, i) => i !== index) }));
    setSelected(null);
  };
  const area = layout?.widget_area;

  return (
    <div className={columns.page}>
      <OverviewHeader
        actions={
          <>
            <Button onClick={() => setShowKeys(!showKeys)}>{showKeys ? "Hide keys" : "Show keys"}</Button>
            <ApplyDraft state={applyState({ converting: false, needsSetup, onKeyboard: cantShow === null, unsaved: edited, changed: changed || draftLayers.edited, applying })} updating={updating} onApply={() => void apply()} />
          </>
        }
      />

      {problem ? (
        <Problem>{problem}</Problem>
      ) : (
        cantShow !== null && <Problem>{`The keyboard isn't using this theme, because its saved packages can't be used. Apply it again to replace them. ${cantShow}`}</Problem>
      )}
      {active.state === "failed" && <Problem>{describeError(active.error)}</Problem>}
      {library.problems.map((text) => (
        <Problem key={text}>{text}</Problem>
      ))}
      {tilesFailed && <Problem>{describeLibraryError(tilesFailed)}</Problem>}

      <div className={columns.columns}>
        <section aria-label="Keyboard preview" className={columns.preview}>
          <div className={styles.stage}>
            <div className={styles.panel} ref={panelRef} onPointerDown={() => setSelected(null)}>
              <BackgroundThumb className={styles.layer} background={background} values={draft.background.options ?? {}} live={!liveStream} />
              {liveStream && <StreamLayer key={liveStream} className={styles.layer} name={liveStream} />}
              {/* Over the background and under the widgets and keys, as on the keyboard */}
              <EffectLayer picture={effectPreview.picture} />
              {area && <div className={styles.area} style={placed(area)} />}
              {layout &&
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
                      style={placed(box)}
                      onPointerDown={(e) => startDrag(e, i, { kind: "move" })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") setSelected(i);
                        if (e.key === "Delete" || e.key === "Backspace") removeWidget(i);
                      }}
                    >
                      <WidgetTile tile={tiles.at(i)} title={titleOf(widget.package)} />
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
                      press(i, true);
                    }}
                    onPointerUp={() => press(i, false)}
                    onPointerLeave={(e) => e.buttons > 0 && press(i, false)}
                  >
                    {layout.labels[i]}
                  </button>
                ))}
            </div>
            <div className={styles.controls}>
              {ghost?.guides.map((guide) => <span key={`${guide.axis}${guide.at}`} className={styles.guide} style={guideStyle(guide)} />)}
              {selected !== null && selectedWidget && (
                <WidgetFrame
                  index={selected}
                  widget={selectedWidget}
                  ghost={ghost}
                  title={titleOf(selectedWidget.package)}
                  summary={summaryOf(selectedWidget.package)}
                  panelWidth={panelWidth}
                  onDrag={startDrag}
                  onRemove={removeWidget}
                />
              )}
            </div>
          </div>
        </section>

        <aside className={columns.aside}>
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
              <StreamCard chosen={draft.stream ?? null} attached={attached} streams={streams} />
              <BackgroundCard
                background={background}
                editable={!!known && background.id !== BUILT_IN_BACKGROUND}
                hasOptions={!!optionsSource}
                onOptions={() => setOptionsOpen(true)}
                runsOn={canRunOnHost ? (draft.background.runs_on ?? "keyboard") : null}
                onRunsOn={(runs_on) => setDraft((d) => ({ ...d, background: { ...d.background, runs_on } }))}
              />
              <EffectCard id={effectId} title={effectTitle} saved={savedEffect} />
              <WidgetsCard widgets={placedWidgets} selected={selected} onSelect={setSelected} titleOf={titleOf} summaryOf={summaryOf} />
              {selected !== null && selectedWidget && (
                <SelectedWidget
                  key={`${selected}:${selectedWidget.package}`}
                  widget={selectedWidget}
                  summary={summaryOf(selectedWidget.package)}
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
