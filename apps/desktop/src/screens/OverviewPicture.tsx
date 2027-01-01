import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode, type Ref } from "react";
import { usePanelLayout } from "../panelLayout";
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
  type WidgetLayerChange,
} from "../bindings";
import { KeyCaps, placedOnPanel, type CapLook } from "../components/KeyPreview";
import { overviewClass } from "../components/OverviewParts";
import { BackgroundThumb, StreamLayer } from "../components/Thumbs";
import { previewedOf, useEffectPreview } from "../effects";
import { refreshStreams, useGlassdeckd } from "../glassdeckd";
import { itemsOf, keyOf, shownKeys, useKeySets, useLayers, usePlacedFaces } from "../keyLayers";
import { Latest, useLatest } from "../latest";
import { useImportCount } from "../imports";
import { BUILT_IN, useBuiltInBackground, type Answer, type Listed } from "../library";
import { describeLibraryError } from "../libraryErrors";
import type { Box } from "../placement";
import { nextPreviewRun, pngUrl } from "../previews";
import { usePlacedKeys } from "../previewWasm";
import pageStyles from "../components/Page.module.css";
import { t } from "../texts";

export type View = "base" | "fn";

export function stackOf(theme: Theme, view: View): StackEntry[] {
  return (view === "fn" ? theme.stacks?.fn : theme.stacks?.base) ?? [];
}

/** What the background card says when the theme names a background that isn't in the library. */
const MISSING_BACKGROUND = t("overview.missingBackground");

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

/** Outlives the Overview, so coming back to it doesn't blank the widgets. */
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

function tileOf(change: WidgetLayerChange, packages: string[]): Tile {
  switch (change.state) {
    case "tile":
      return { png: change.png };
    case "missing":
      return { stopped: t("overview.widgetMissing", { package: packages[change.index] ?? "" }) };
    case "stopped":
      return { stopped: t("errors.previewFailed") };
  }
}

/** Every placed widget running at once, and why they couldn't start, if they couldn't. */
function useWidgetTiles(widgets: ThemeWidget[]): LibraryError | null {
  const [failed, setFailed] = useState<LibraryError | null>(null);
  const key = JSON.stringify(widgets.map((w) => [w.package, w.w, w.h, w.options]));
  const run = useRef<PreviewRun | null>(null);
  const packages = useRef<string[]>([]);

  useEffect(() => {
    const listening = events.widgetLayerUpdate.listen(({ payload }) => {
      if (payload.run !== run.current) return;
      const change = payload.change;
      TILES.at(change.index).set(tileOf(change, packages.current));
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
    packages.current = widgets.map((w) => w.package);
    const placed = widgets.map((w) => ({ package: w.package, size: { w: w.w, h: w.h }, values: w.options ?? {} }));
    void commands.previewWidgetLayer(placed, started).then((result) => {
      if (result.status === "error" && run.current === started) setFailed(result.error);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return failed;
}

type Library<T> = Listed<{ items: T[] }>;

function listed<T, L>(answer: Answer<L>, items: (list: L) => T[]): Library<T> {
  return answer.status === "ok" ? { state: "ready", items: items(answer.data) } : { state: "failed", error: answer.error };
}

function useLibrary() {
  const [backgrounds, setBackgrounds] = useState<Library<BackgroundSummary>>({ state: "loading" });
  const [widgets, setWidgets] = useState<Library<WidgetSummary>>({ state: "loading" });
  const [effects, setEffects] = useState<Library<EffectSummary>>({ state: "loading" });
  const builtIn = useBuiltInBackground();
  const imports = useImportCount();
  useEffect(() => {
    void commands.listBackgrounds().then((r) => setBackgrounds(listed(r, (l) => l.backgrounds)));
    void commands.listWidgets().then((r) => setWidgets(listed(r, (l) => l.widgets)));
    void commands.listEffects().then((r) => setEffects(listed(r, (l) => l.effects)));
  }, [imports]);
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
  const layout = usePanelLayout();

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
function useKeyLooks(draft: Theme, layout: PanelLayout | null, view: View, selected: string | null = null): { looks: CapLook[]; fnKeys: number[] } {
  const layers = itemsOf(useLayers());
  const sets = itemsOf(useKeySets());
  const placedFace = usePlacedFaces(sets, layers.map(shownKeys), view === "fn");
  const placedKeys = usePlacedKeys();
  if (!layout) return { looks: [], fnKeys: [] };

  const fnKeys = layout.slots.flatMap((slot, i) => (slot === null ? [i] : []));
  const slots = Object.fromEntries(layers.map((l) => [l.id, Object.keys(l.shown)]));
  const shown = placedKeys?.(stackOf(draft, view), slots) ?? [];
  const chosen = (selected && placedKeys?.([{ layer: selected }], slots)) || [];
  const dimmed = layers.some((l) => l.id === selected);
  const looks = layout.keys.map((_, i): CapLook => {
    const isFn = fnKeys.includes(i);
    const at = chosen[i] ?? shown[i];
    const from = at ? layers.findIndex((l) => l.id === at.layer) : -1;
    const key = at && layers[from]?.shown[at.slot];
    return {
      cap: key ? { kind: "placed", face: placedFace(from, at.slot), title: keyOf(sets, key.set, key.id)?.key.title ?? key.id } : { kind: "plain", dim: dimmed && !isFn },
      background: isFn && view === "fn" ? "var(--fn-cap)" : undefined,
      border: chosen[i] ? "2px solid var(--accent-soft)" : undefined,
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

export type Picture = ReturnType<typeof useOverviewPicture>;

type PictureProps = {
  picture: Picture;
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
function OverviewPicture({ picture, theme, looks, onPress, panelRef, boxOf = (widget) => widget, editing }: PictureProps) {
  const { layout, library, background } = picture;
  const stream = picture.attached ? theme.stream : null;
  const titleOf = (id: string) => library.widgets.find((w) => w.id === id)?.title ?? id;
  const widgetProps = (title: string, i: number) =>
    editing
      ? {
          role: "button",
          tabIndex: 0,
          "aria-label": t("overview.select", { title }),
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

/** What one of the Overview's tabs puts on the keyboard and around it. */
export type OverviewTab = Pick<PictureProps, "panelRef" | "boxOf" | "editing"> & {
  /** The stack the keys show, and the layer picked out on them */
  view: View;
  layer?: string | null;
  onFnKey?: () => void;
  problems?: string[];
  /** Over the keyboard, reaching past its edges */
  over?: ReactNode;
  under?: ReactNode;
  aside: ReactNode;
};

/** The keyboard, the row under it and a side panel, as `tab` has them. The keyboard stays as tabs change. */
export function OverviewColumns({ picture, theme, showKeys, tab }: { picture: Picture; theme: Theme; showKeys: boolean; tab: OverviewTab }) {
  const { looks, fnKeys } = useKeyLooks(theme, picture.layout, tab.view, tab.layer);
  return (
    <div className={pageStyles.columns}>
      <section aria-label={t("common.keyboardPreview")} className={pageStyles.main}>
        <div className={overviewClass.stage}>
          <OverviewPicture
            picture={picture}
            theme={theme}
            looks={showKeys ? looks : null}
            onPress={(key) => fnKeys.includes(key) && tab.onFnKey?.()}
            panelRef={tab.panelRef}
            boxOf={tab.boxOf}
            editing={tab.editing}
          />
          <div className={overviewClass.controls}>{tab.over}</div>
        </div>
        <div className={overviewClass.below}>
          {tab.under}
          <span className={overviewClass.panelNote}>{t("overview.panelSize")}</span>
        </div>
      </section>
      <aside className={pageStyles.aside}>{tab.aside}</aside>
    </div>
  );
}
