import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode, type Ref } from "react";
import {
  BUILT_IN_BACKGROUND,
  commands,
  EFFECT_SCALE,
  events,
  PANEL_SIZE,
  type BackgroundSummary,
  type EffectPicture,
  type EffectSummary,
  type LibraryError,
  type PanelLayout,
  type PreviewRun,
  type StackEntry,
  type Theme,
  type ThemeWidget,
  type WidgetSummary,
} from "../bindings";
import { KeyCaps, placedOnPanel, type CapLook } from "../components/KeyPreview";
import { overviewClass } from "../components/OverviewParts";
import { BackgroundThumb, StreamLayer } from "../components/Thumbs";
import { previewedOf, useEffectPreview } from "../effects";
import { refreshStreams, useGlassdeckd } from "../glassdeckd";
import { itemsOf as listedItems, keyOf, ordered, useKeySets, useLayers, usePlacedFaces } from "../keyLayers";
import { Latest, useLatest } from "../latest";
import { BUILT_IN, describeLibraryError, useBuiltInBackground, type Answer } from "../library";
import type { Box } from "../placement";
import { nextPreviewRun, pngUrl } from "../previews";

export type View = "base" | "fn";

export function stackOf(theme: Theme, view: View): StackEntry[] {
  return (view === "fn" ? theme.stacks?.fn : theme.stacks?.base) ?? [];
}

/** What the background card says when the theme names a background that isn't in the library. */
const MISSING_BACKGROUND = "Missing background";

/** The key effect layer's size, in its own pixels */
const LAYER = { w: PANEL_SIZE.w * EFFECT_SCALE, h: PANEL_SIZE.h * EFFECT_SCALE };

function onLayer(rect: { x: number; y: number; w: number; h: number }) {
  const percent = (value: number, of: number) => `${(value / of) * 100}%`;
  return { left: percent(rect.x, LAYER.w), top: percent(rect.y, LAYER.h), width: percent(rect.w, LAYER.w), height: percent(rect.h, LAYER.h) };
}

type Tile = { png: string } | { stopped: string };

const sizedPackage = (widget: ThemeWidget) => `${widget.package} ${widget.w}×${widget.h}`;

/** Each placed widget's latest tile, by its place in the theme's widgets. */
class Tiles {
  private readonly latest: Latest<Tile | undefined>[] = [];
  private shown: string[] = [];

  at(index: number): Latest<Tile | undefined> {
    return (this.latest[index] ??= new Latest<Tile | undefined>(undefined));
  }

  /** Forgets the tiles of widgets that aren't where they were. */
  keep(widgets: string[]) {
    this.latest.forEach((tile, i) => {
      if (this.shown[i] !== widgets[i]) tile.set(undefined);
    });
    this.shown = widgets;
  }
}

/** Outlives both tabs, so switching between them doesn't blank the widgets. */
const TILES = new Tiles();

/** One widget's tile: a new frame draws this again, and not the whole picture. */
function WidgetTile({ tile, title }: { tile: Latest<Tile | undefined>; title: string }) {
  const shown = useLatest(tile);
  if (shown && "png" in shown) return <img className={overviewClass.tile} alt={title} src={pngUrl(shown.png)} />;
  return <span title={shown?.stopped}>{title}</span>;
}

/** The key effect's latest frame: a new frame draws this again, and not the whole picture. */
function EffectLayer({ picture }: { picture: Latest<EffectPicture | null> }) {
  const shown = useLatest(picture);
  if (!shown) return null;
  return <img className={overviewClass.effect} alt="" data-layer="key-effect" src={pngUrl(shown.png)} style={onLayer({ x: shown.x, y: shown.y, w: shown.width, h: shown.height })} />;
}

/** Every placed widget running at once, and why they couldn't start, if they couldn't. */
function useWidgetTiles(widgets: ThemeWidget[]): LibraryError | null {
  const [failed, setFailed] = useState<LibraryError | null>(null);
  const key = JSON.stringify(widgets.map((w) => [w.package, w.w, w.h, w.options]));
  const run = useRef<PreviewRun | null>(null);

  useEffect(() => {
    const listening = events.widgetLayerUpdate.listen(({ payload }) => {
      if (payload.run !== run.current) return;
      const change = payload.change;
      TILES.at(change.index).set(change.state === "tile" ? { png: change.png } : { stopped: change.reason });
    });
    return () => {
      void listening.then((unlisten) => unlisten());
      void commands.stopWidgetLayer();
    };
  }, []);

  useEffect(() => {
    setFailed(null);
    TILES.keep(widgets.map(sizedPackage));
    const started = nextPreviewRun();
    run.current = started;
    const placed = widgets.map((w) => ({ package: w.package, size: { w: w.w, h: w.h }, values: w.options ?? {} }));
    void commands.previewWidgetLayer(placed, started).then((result) => {
      if (result.status === "error" && run.current === started) setFailed(result.error);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return failed;
}

/** One of the library's lists, as the Overview loads it. */
type Listed<T> = { state: "loading" } | { state: "ready"; items: T[] } | { state: "failed"; error: LibraryError };

function listed<T, L>(answer: Answer<L>, items: (list: L) => T[]): Listed<T> {
  return answer.status === "ok" ? { state: "ready", items: items(answer.data) } : { state: "failed", error: answer.error };
}

const itemsOf = <T,>(list: Listed<T>): T[] => (list.state === "ready" ? list.items : []);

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

/** Everything the Overview's tabs draw the keyboard from. */
export function useOverviewPicture(draft: Theme | null) {
  const library = useLibrary();
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  const streams = useGlassdeckd((s) => s.streams);
  const streamStatus = useGlassdeckd((s) => (s.connection.state === "connected" ? s.connection.status.stream : null));
  const streamPlaying = streamStatus && "playing" in streamStatus ? streamStatus.playing : null;
  useEffect(() => {
    void refreshStreams();
  }, [streamStatus === null, streamPlaying, streamStatus?.state === "streaming"]);

  const known = draft ? library.backgrounds.find((b) => b.id === draft.background.package) : undefined;
  const backgroundId = draft?.background.package ?? BUILT_IN_BACKGROUND;
  const effectId = draft?.effect?.package ?? null;
  const effect = useEffectPreview(effectId ? previewedOf(effectId) : null, effectId ?? "");
  const tilesFailed = useWidgetTiles(draft?.widgets ?? []);
  return {
    library,
    layout,
    streams,
    /** The chosen stream is attached right now, so it overrides the background, on the keyboard and here. */
    attached: !!draft?.stream && streams.some((s) => s.name === draft.stream),
    known,
    background: known ?? { ...BUILT_IN, id: backgroundId, title: library.read.backgrounds ? MISSING_BACKGROUND : backgroundId },
    effect: effect.picture,
    tilesFailed,
    /** A clicked key goes to the key effect and to a canvas background, as a real press does on the keyboard. */
    press: (key: number, down: boolean) => {
      effect.press(key, down);
      void commands.pressCanvasKey(key, down);
    },
  };
}

/** How each key looks with the theme's layers on it, and which keys are Fn. With a `selected` layer, its keys stand out. */
export function useKeyLooks(draft: Theme | null, layout: PanelLayout | null, view: View, selected: string | null = null): { looks: CapLook[]; fnKeys: number[] } {
  const layers = listedItems(useLayers());
  const sets = listedItems(useKeySets());
  const placedFace = usePlacedFaces(sets, layers.map((l) => l.layer));
  if (!draft || !layout) return { looks: [], fnKeys: [] };

  const fnKeys = layout.slots.flatMap((slot, i) => (slot === null ? [i] : []));
  const live = ordered(stackOf(draft, view)).filter((e) => !e.controlled);
  const layerById = (id: string) => layers.find((l) => l.id === id)?.layer;
  const placedAt = (layerId: string, key: number) => {
    const slot = layout.slots[key];
    return slot ? layerById(layerId)?.slots[slot] : undefined;
  };
  const looks = layout.keys.map((_, i): CapLook => {
    const isFn = fnKeys.includes(i);
    const slot = layout.slots[i];
    const mine = selected ? placedAt(selected, i) : undefined;
    const topLayer = mine ? selected : live.find((e) => placedAt(e.layer, i))?.layer;
    const top = topLayer ? placedAt(topLayer, i) : undefined;
    const known = top ? keyOf(sets, top.set, top.key) : null;
    return {
      cap: slot && top ? { kind: "placed", face: placedFace(layers.findIndex((l) => l.id === topLayer), slot), title: known?.key.title ?? top.key } : { kind: "plain", dim: !!selected && !!layerById(selected) && !isFn },
      background: isFn && view === "fn" ? "var(--fn-cap)" : undefined,
      border: mine ? "2px solid var(--accent-soft)" : undefined,
    };
  });
  return { looks, fnKeys };
}

type Editing = {
  selected: number | null;
  clear: () => void;
  grab: (e: ReactPointerEvent, index: number) => void;
  select: (index: number) => void;
  remove: (index: number) => void;
};

type PictureProps = {
  picture: ReturnType<typeof useOverviewPicture>;
  theme: Theme;
  /** Null hides the keys */
  looks: CapLook[] | null;
  onPress?: (key: number) => void;
  panelRef?: Ref<HTMLDivElement>;
  boxOf?: (widget: ThemeWidget, index: number) => Box;
  /** The Layout tab's: without it the widgets can't be picked or moved */
  editing?: Editing;
};

/** The keyboard as the theme makes it look: the same on both of the Overview's tabs. */
export function OverviewPicture({ picture, theme, looks, onPress, panelRef, boxOf = (widget) => widget, editing }: PictureProps) {
  const { layout, library, background } = picture;
  const stream = picture.attached ? theme.stream : null;
  const titleOf = (id: string) => library.widgets.find((w) => w.id === id)?.title ?? id;
  const widgetProps = (title: string, i: number) =>
    editing
      ? {
          role: "button",
          tabIndex: 0,
          "aria-label": `Select ${title}`,
          "aria-pressed": editing.selected === i,
          onPointerDown: (e: ReactPointerEvent) => editing.grab(e, i),
          onKeyDown: (e: React.KeyboardEvent) => {
            if (e.key === "Enter" || e.key === " ") editing.select(i);
            if (e.key === "Delete" || e.key === "Backspace") editing.remove(i);
          },
        }
      : { "data-still": true };
  return (
    <div className={overviewClass.panel} ref={panelRef} onPointerDown={editing?.clear}>
      <BackgroundThumb className={overviewClass.layer} background={background} values={theme.background.options ?? {}} live={!stream} />
      {stream && <StreamLayer key={stream} className={overviewClass.layer} name={stream} />}
      {/* Over the background and under the widgets and keys, as on the keyboard */}
      <EffectLayer picture={picture.effect} />
      {layout && <div className={overviewClass.area} style={placedOnPanel(layout.widget_area)} />}
      {layout &&
        theme.widgets?.map((widget, i) => (
          <div key={i} className={overviewClass.widget} style={placedOnPanel(boxOf(widget, i))} {...widgetProps(titleOf(widget.package), i)}>
            <WidgetTile tile={TILES.at(i)} title={titleOf(widget.package)} />
          </div>
        ))}
      {layout && looks && <KeyCaps layout={layout} looks={looks} onPress={onPress} onHold={picture.press} />}
    </div>
  );
}

/** The row under the keyboard: a tab's own controls, then what panel it is. */
export function UnderPicture({ children }: { children?: ReactNode }) {
  return (
    <div className={overviewClass.below}>
      {children}
      <span className={overviewClass.panelNote}>1920 × 1080 panel, ANSI</span>
    </div>
  );
}
