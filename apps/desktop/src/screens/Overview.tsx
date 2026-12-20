import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from "react";
import { useLocation, useMatch } from "react-router";
import {
  BUILT_IN_BACKGROUND,
  BUILT_IN_EFFECT,
  PANEL_SIZE,
  SMALLEST_WIDGET,
  type BackgroundSummary,
  type EffectSummary,
  type PanelLayout,
  type RunsOn,
  type StreamEntry,
  type ThemeWidget,
  type WidgetSummary,
} from "../bindings";
import { Button, ButtonLink, Card, Columns, Inline, PlainButton, Segments, Select, Stack, Text, TextLink } from "../ui";
import { BACK_TO_OVERVIEW } from "../components/PageHeader";
import { IncompatibleSign } from "../components/Incompatible";
import { BackgroundThumb } from "../components/Thumbs";
import { Loading } from "../components/Loading";
import { Problem } from "../components/Problem";
import { applyState, useApplyTheme, useNeedsApplying, type ApplyState } from "../applying";
import { setDraft, sameTheme, useSeededDraft } from "../draft";
import { describeError, shownTheme, themeProblem, useGlassdeckd, type ActiveTheme, type Connection } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { describeLibraryError } from "../library";
import { RING_TITLE, useEffectStill } from "../effects";
import { pngUrl } from "../previews";
import { dragTo, nudged, snapTargets, wholeArea, type Box, type Drag, type Guide } from "../placement";
import { BackgroundOptionsDrawer, useBackgroundOptionsSource } from "./BackgroundOptionsDrawer";
import { SelectedWidget } from "./SelectedWidget";
import { placedOnPanel } from "../components/KeyPreview";
import { gripsFor, SelectionFrame } from "../components/SelectionFrame";
import { addedWidget } from "./Widgets";
import { useKeyLayersTab } from "./KeyLayersTab";
import { KEY_LAYERS_PATH, OverviewHeader } from "./OverviewHeader";
import { OverviewPicture, UnderPicture, useKeyLooks, useOverviewPicture } from "./OverviewPicture";
import { useDraftLayers } from "../keyLayers";
import pageStyles from "../components/Page.module.css";
import { overviewClass } from "../components/OverviewParts";
import { thumbClass } from "../components/Thumbs";
import { AddLink } from "../components/AddButton";


const MISSING_EFFECT = "Missing effect";
const NO_EFFECT = "None";
/** The effect's still in the Key effect card, or nothing for None. */
function EffectThumb({ id }: { id: string }) {
  const still = useEffectStill(id);
  if (still.state !== "ready" || !still.picture) return null;
  return <img className={overviewClass.effectStill} alt="" src={pngUrl(still.picture.png)} />;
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
function ApplyDraft({ state, updating, onApply }: { state: Exclude<ApplyState, "converting">; updating: boolean; onApply: () => void }) {
  switch (state) {
    case "set up":
      return (
        <>
          <TextLink to="/keyboard" className="text-sm">
            Set up the keyboard to apply
          </TextLink>
          <Button variant="primary" disabled>
            Apply to keyboard
          </Button>
        </>
      );
    case "up to date":
      return (
        <Button variant="done" disabled>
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
    <Card
      title="Stream"
      side={
        <span className={overviewClass.live} data-live={attached || undefined} data-hidden={!chosen || undefined} aria-hidden={!chosen || undefined}>
          Live
        </span>
      }
    >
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
    </Card>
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
    <Card title="Background">
      <Inline gap="md">
        <BackgroundThumb className={thumbClass.small} background={background} />
        <Text weight="semibold" className="flex-1 min-w-0">
          {background.title}
        </Text>
        <IncompatibleSign pkg={background} size={18} />
      </Inline>
      <Columns cols={3} gap="sm">
        <ButtonLink size="compact" to="/choose/background">
          Change
        </ButtonLink>
        {editable ? (
          <ButtonLink size="compact" to={`/backgrounds/${background.id}`} state={BACK_TO_OVERVIEW}>
            Edit
          </ButtonLink>
        ) : (
          <Button size="compact" disabled>
            Edit
          </Button>
        )}
        <Button size="compact" className={overviewClass.optionsButton} disabled={!hasOptions} onClick={onOptions}>
          Options
        </Button>
      </Columns>
      {runsOn && <Segments fill label="Runs on" options={RUNS_ON} value={runsOn} onChange={onRunsOn} />}
    </Card>
  );
}

function EffectCard({ id, title, saved }: { id: string | null; title: string; saved: EffectSummary | undefined }) {
  return (
    <Card title="Key effect">
      <Inline gap="md">
        <div className={overviewClass.effectThumb}>{id && <EffectThumb id={id} />}</div>
        <Text weight="semibold" className="flex-1 min-w-0">
          {title}
        </Text>
        <IncompatibleSign pkg={saved} size={18} />
      </Inline>
      <Columns cols={2} gap="sm">
        <ButtonLink size="compact" to="/choose/effect">
          Change
        </ButtonLink>
        {saved ? (
          <ButtonLink size="compact" to={`/effects/${saved.id}`} state={BACK_TO_OVERVIEW}>
            Edit
          </ButtonLink>
        ) : (
          <Button size="compact" disabled>
            Edit
          </Button>
        )}
      </Columns>
    </Card>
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
    <Card title="Widgets" list side={<AddLink label="Add widget" to="/choose/widget" />}>
      <Stack gap="xs" className="overflow-y-auto" style={{ maxHeight: 232 }}>
        {widgets.map((widget, i) => (
          <PlainButton className={overviewClass.widgetRow} key={i} aria-pressed={selected === i} onClick={() => onSelect(i)}>
            <Inline gap="sm" grow>
              <Text weight="medium" truncate className="min-w-0">
                {titleOf(widget.package)}
              </Text>
              <IncompatibleSign pkg={summaryOf(widget.package)} />
            </Inline>
            <Text mono size="xs" tone="muted" style={{ whiteSpace: "nowrap" }}>
              {widget.x}, {widget.y} {widget.w}×{widget.h}
            </Text>
          </PlainButton>
        ))}
      </Stack>
    </Card>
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
      style={placedOnPanel(box)}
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

/** One page for both tabs, so switching between them keeps the keyboard and everything it has loaded. */
export function Overview() {
  const onKeyLayers = useMatch(KEY_LAYERS_PATH) !== null;
  const connection = useGlassdeckd((s) => s.connection);
  const active = useGlassdeckd((s) => s.theme);
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const shown = useGlassdeckd(shownTheme);
  const cantShow = useGlassdeckd(themeProblem);
  const draft = useSeededDraft();
  const picture = useOverviewPicture(draft);
  const { layout, library, background, known, streams, attached } = picture;
  const keyLayers = useKeyLayersTab(draft);
  const { looks, fnKeys } = useKeyLooks(draft, layout, onKeyLayers ? keyLayers.view : "base", onKeyLayers ? keyLayers.selected : null);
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
  useArrowNudge(onKeyLayers ? null : selected, panel);

  const edited = useMemo(() => !!draft && !!shown && !sameTheme(draft, shown), [draft, shown]);
  const effectId = draft?.effect?.package ?? null;
  const controllerId = draft?.stacks?.controller ?? null;
  const draftLayers = useDraftLayers(draft);
  const changed = useNeedsApplying(draft ? [draft.background.package, ...placedWidgets.map((w) => w.package), ...(effectId ? [effectId] : []), ...draftLayers.keySets, ...(controllerId ? [controllerId] : [])] : []);
  const optionsSource = useBackgroundOptionsSource(background);
  const canRunOnHost = known?.kind === "canvas" && known.id !== BUILT_IN_BACKGROUND;
  const [optionsOpen, setOptionsOpen] = useState(false);
  useEffect(() => setOptionsOpen(false), [background.id]);

  const apply = async () => {
    if (draft) await applyTheme(draft);
  };

  if (connection.state === "lost") {
    return (
      <div className={pageStyles.page}>
        <OverviewHeader />
        <Problem>{describeError(connection.error)}</Problem>
      </div>
    );
  }
  if (!draft) {
    const waiting = waitingFor(connection, active);
    return (
      <div className={pageStyles.page}>
        <OverviewHeader />
        {waiting !== null ? (
          <div className={pageStyles.columns}>
            <section aria-label="Keyboard preview" className={pageStyles.main}>
              <div className={overviewClass.panel}>
                <Loading label={waiting} />
              </div>
            </section>
            <aside className={pageStyles.aside} />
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
  const editing = {
    selected,
    clear: () => setSelected(null),
    grab: (e: ReactPointerEvent, index: number) => startDrag(e, index, { kind: "move" }),
    select: setSelected,
    remove: removeWidget,
  };

  return (
    <div className={pageStyles.page}>
      <OverviewHeader
        actions={
          <>
            {!onKeyLayers && <Button onClick={() => setShowKeys(!showKeys)}>{showKeys ? "Hide keys" : "Show keys"}</Button>}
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
      {[...library.problems, ...(onKeyLayers ? keyLayers.problems : [])].map((text) => (
        <Problem key={text}>{text}</Problem>
      ))}
      {picture.tilesFailed && <Problem>{describeLibraryError(picture.tilesFailed)}</Problem>}

      <div className={pageStyles.columns}>
        <section aria-label="Keyboard preview" className={pageStyles.main}>
          <div className={overviewClass.stage}>
            <OverviewPicture
              picture={picture}
              theme={draft}
              looks={showKeys || onKeyLayers ? looks : null}
              onPress={(key) => onKeyLayers && fnKeys.includes(key) && keyLayers.toggleFn()}
              panelRef={panelRef}
              boxOf={(widget, i) => (ghost?.index === i ? ghost.box : widget)}
              editing={onKeyLayers ? undefined : editing}
            />
            <div className={overviewClass.controls}>
              {ghost?.guides.map((guide) => <span key={`${guide.axis}${guide.at}`} className={overviewClass.guide} style={guideStyle(guide)} />)}
              {!onKeyLayers && selected !== null && selectedWidget && (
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
          <UnderPicture>{onKeyLayers && keyLayers.under}</UnderPicture>
        </section>

        <aside className={pageStyles.aside}>
          {onKeyLayers ? (
            keyLayers.aside
          ) : optionsOpen && optionsSource ? (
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
