import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from "react";
import { useLocation } from "react-router";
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
  type Theme,
  type ThemeWidget,
  type WidgetSummary,
} from "../bindings";
import { Button, ButtonLink, Card, Columns, Inline, PlainButton, Segments, Select, Stack, Text } from "../ui";
import { AddLink } from "../components/AddButton";
import { BACK_TO_OVERVIEW } from "../components/PageHeader";
import { IncompatibleSign } from "../components/Incompatible";
import { placedOnPanel } from "../components/KeyPreview";
import { overviewClass } from "../components/OverviewParts";
import { gripsFor, SelectionFrame } from "../components/SelectionFrame";
import { BackgroundThumb, thumbClass } from "../components/Thumbs";
import { setDraft, useDraft } from "../draft";
import { RING_TITLE, useEffectStill } from "../effects";
import { canRunOnHost } from "../library";
import { dragTo, nudged, snapTargets, wholeArea, type Box, type Drag, type Guide } from "../placement";
import { pngUrl } from "../previews";
import { BackgroundOptionsDrawer, useBackgroundOptionsSource } from "./BackgroundOptionsDrawer";
import type { OverviewTab, Picture } from "./OverviewPicture";
import { SelectedWidget } from "./SelectedWidget";
import { addedWidget } from "./Widgets";
import { t } from "../texts";

const MISSING_EFFECT = t("overview.missingEffect");
const NO_EFFECT = t("common.none");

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

const RUNS_ON: { value: RunsOn; name: ReactNode }[] = [
  {
    value: "keyboard",
    name: (
      <>
        <svg width="18" height="18" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="1.5" y="5" width="19" height="12" rx="2.5" />
          <path d="M5 9h1M8 9h1M11 9h1M14 9h1M17 9h1M7 13h8" />
        </svg>
        {t("common.keyboard")}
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
        {t("overview.thisDevice")}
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
      title={t("overview.stream")}
      side={
        <span className={overviewClass.live} data-live={attached || undefined} data-hidden={!chosen || undefined} aria-hidden={!chosen || undefined}>
          {t("overview.live")}
        </span>
      }
    >
      <Select
        label={t("overview.stream")}
        mono
        value={chosen ?? ""}
        onChange={(stream) => setDraft((d) => ({ ...d, stream: stream || null }))}
        options={[
          { value: "", label: t("common.none") },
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
    <Card title={t("common.background")}>
      <Inline gap="md">
        <BackgroundThumb className={thumbClass.small} background={background} />
        <Text weight="semibold" className="flex-1 min-w-0">
          {background.title}
        </Text>
        <IncompatibleSign pkg={background} size={18} />
      </Inline>
      <Columns cols={3} gap="sm">
        <ButtonLink size="compact" to="/choose/background">
          {t("common.change")}
        </ButtonLink>
        {editable ? (
          <ButtonLink size="compact" to={`/backgrounds/${background.id}`} state={BACK_TO_OVERVIEW}>
            {t("common.edit")}
          </ButtonLink>
        ) : (
          <Button size="compact" disabled>
            {t("common.edit")}
          </Button>
        )}
        <Button size="compact" className={overviewClass.optionsButton} disabled={!hasOptions} onClick={onOptions}>
          {t("common.options")}
        </Button>
      </Columns>
      {runsOn && <Segments fill label={t("overview.runsOn")} options={RUNS_ON} value={runsOn} onChange={onRunsOn} />}
    </Card>
  );
}

function EffectCard({ id, title, saved }: { id: string | null; title: string; saved: EffectSummary | undefined }) {
  return (
    <Card title={t("common.keyEffect")}>
      <Inline gap="md">
        <div className={overviewClass.effectThumb}>{id && <EffectThumb id={id} />}</div>
        <Text weight="semibold" className="flex-1 min-w-0">
          {title}
        </Text>
        <IncompatibleSign pkg={saved} size={18} />
      </Inline>
      <Columns cols={2} gap="sm">
        <ButtonLink size="compact" to="/choose/effect">
          {t("common.change")}
        </ButtonLink>
        {saved ? (
          <ButtonLink size="compact" to={`/effects/${saved.id}`} state={BACK_TO_OVERVIEW}>
            {t("common.edit")}
          </ButtonLink>
        ) : (
          <Button size="compact" disabled>
            {t("common.edit")}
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
    <Card title={t("common.widgets")} list side={<AddLink label={t("overview.addWidget")} to="/choose/widget" />}>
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

/** The place of the selected widget in the draft's list, until another list takes its place. */
function useSelectedWidget(added: number | null) {
  const list = useDraft((s) => s.widgetLists);
  const [selected, setSelected] = useState({ at: added, list });
  const select = useCallback((at: number | null) => setSelected({ at, list: useDraft.getState().widgetLists }), []);
  return [selected.list === list ? selected.at : null, select] as const;
}

/** The Overview's Layout tab: the widgets placed on the keyboard, and what's behind them. */
export function useLayoutTab(draft: Theme, picture: Picture, shown: boolean): OverviewTab {
  const { layout, library, background, known } = picture;
  const added = addedWidget(useLocation().state);
  const [selected, setSelected] = useSelectedWidget(added);
  const panel = useRef<HTMLDivElement>(null);
  const [measurePanel, panelWidth] = useWidth();
  const panelRef = useCallback(
    (element: HTMLDivElement | null) => {
      panel.current = element;
      measurePanel(element);
    },
    [measurePanel],
  );
  const widgets = draft.widgets ?? [];
  const summaryOf = (id: string) => library.widgets.find((w) => w.id === id);
  const titleOf = (id: string) => summaryOf(id)?.title ?? id;
  const { ghost, startDrag } = useWidgetDrag({ panel, layout, widgets, summaryOf, select: setSelected });
  useArrowNudge(shown ? selected : null, panel);

  const optionsSource = useBackgroundOptionsSource(background);
  const [optionsOpen, setOptionsOpen] = useState(false);
  useEffect(() => setOptionsOpen(false), [background.id]);

  const effectId = draft.effect?.package ?? null;
  const savedEffect = effectId ? library.effects.find((e) => e.id === effectId) : undefined;
  const effectTitle = effectId === null ? NO_EFFECT : effectId === BUILT_IN_EFFECT ? RING_TITLE : (savedEffect?.title ?? (library.read.effects ? MISSING_EFFECT : effectId));
  const selectedWidget = selected === null ? undefined : widgets[selected];
  const removeWidget = (index: number) => {
    setDraft((d) => ({ ...d, widgets: (d.widgets ?? []).filter((_, i) => i !== index) }));
    setSelected(null);
  };

  return {
    view: "base",
    panelRef,
    boxOf: (widget, i) => (ghost?.index === i ? ghost.box : widget),
    editing: {
      selected,
      clear: () => setSelected(null),
      grab: (e, index) => startDrag(e, index, { kind: "move" }),
      select: setSelected,
      remove: removeWidget,
    },
    over: (
      <>
        {ghost?.guides.map((guide) => <span key={`${guide.axis}${guide.at}`} className={overviewClass.guide} style={guideStyle(guide)} />)}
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
      </>
    ),
    aside:
      optionsOpen && optionsSource ? (
        <BackgroundOptionsDrawer
          background={background}
          source={optionsSource}
          chosen={draft.background.options ?? {}}
          onChange={(options) => setDraft((d) => ({ ...d, background: { ...d.background, options } }))}
          onClose={() => setOptionsOpen(false)}
        />
      ) : (
        <>
          <StreamCard chosen={draft.stream ?? null} attached={picture.attached} streams={picture.streams} />
          <BackgroundCard
            background={background}
            editable={!!known && background.id !== BUILT_IN_BACKGROUND}
            hasOptions={!!optionsSource}
            onOptions={() => setOptionsOpen(true)}
            runsOn={known && canRunOnHost(known) ? (draft.background.runs_on ?? "keyboard") : null}
            onRunsOn={(runs_on) => setDraft((d) => ({ ...d, background: { ...d.background, runs_on } }))}
          />
          <EffectCard id={effectId} title={effectTitle} saved={savedEffect} />
          <WidgetsCard widgets={widgets} selected={selected} onSelect={setSelected} titleOf={titleOf} summaryOf={summaryOf} />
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
      ),
  };
}
