import { useEffect, useMemo, useRef, useState, type ComponentProps, type PointerEvent as ReactPointerEvent } from "react";
import { commands, type Half, type ResourceFile, type ResourceList } from "../bindings";
import { usePathDrop } from "../fileDrop";
import { BROWSING, nextMode, type GalleryMode, type Target } from "../galleryMode";
import { importsOf, useImportCount } from "../imports";
import { type Answer } from "../library";
import { describeGalleryProblem, describeLibraryError } from "../libraryErrors";
import { fileSrc } from "../previews";
import { changedLine, movesFor, rewrite, usageLine, usages, type ResourceMove } from "../resourceRefs";
import { Button, classes, Input, PlainButton, plainClass, Segments, Toast, useUndoToast } from "../ui";
import styles from "./ResourceGallery.module.css";
import { AddGifDialog, SHEET_SUFFIX, SpritePlayer, TimingDialog, UseAsSpriteDialog, sizeText, spriteFacts } from "./Sprites";
import { matchesQuery } from "../search";
import { t } from "../texts";

type Files = Record<string, string>;

const HALVES: { half: Half; name: string }[] = [
  { half: "keyboard", name: t("common.keyboard") },
  { half: "host", name: t("resources.host") },
];
type Show = "all" | "icons" | "gifs" | "pictures";
const SHOWS: { value: Show; name: string }[] = [
  { value: "all", name: t("common.all") },
  { value: "icons", name: t("resources.icons") },
  { value: "gifs", name: t("resources.gifs") },
  { value: "pictures", name: t("resources.pictures") },
];
const showOf = (path: string): Show => (/\.svg$/i.test(path) ? "icons" : /\.gif$/i.test(path) || path.endsWith(SHEET_SUFFIX) ? "gifs" : IMAGE.test(path) ? "pictures" : "all");
const withoutExtension = (path: string) => path.replace(/\.[^./]+$/, "");

const IMAGE = /\.(svg|png|jpe?g|gif|webp)$/i;
const GIF = /\.gif$/i;
const FONT = /\.(ttf|otf)$/i;
/** How far the pointer goes before a press on a tile becomes a drag */
const DRAG_START_PX = 5;
/** The dragged tile trails the pointer, so the folder under it still shows "Move here" */
const GHOST_OFFSET_PX = 14;

export type Thumb = { url: string; w: number; h: number };

const baseName = (path: string) => path.split("/").pop() ?? path;
const parentOf = (path: string) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
const joined = (folder: string, name: string) => (folder ? `${folder}/${name}` : name);
const halfName = (half: Half) => HALVES.find((h) => h.half === half)?.name ?? half;

/** The folder a tile is over, from the `data-drop-half` and `data-drop-folder` the gallery puts on its drop targets. */
function targetOf(element: HTMLElement): Target {
  const half = HALVES.find((h) => h.half === element.dataset.dropHalf)?.half;
  if (!half) throw new Error(`A drop target's half is ${element.dataset.dropHalf}`);
  return { half, folder: element.dataset.dropFolder ?? "" };
}

function kindOf(path: string): "sprite" | "image" | "font" | "data" {
  if (path.endsWith(SHEET_SUFFIX)) return "sprite";
  if (IMAGE.test(path)) return "image";
  if (FONT.test(path)) return "font";
  return "data";
}

/** A file's name as its tile shows it: a sprite without `.sprite.json` */
function shownName(path: string): string {
  const name = baseName(path);
  return name.endsWith(SHEET_SUFFIX) ? name.slice(0, -SHEET_SUFFIX.length) : name;
}

function kindName(path: string): string {
  const ext = path.split(".").pop()?.toUpperCase() ?? "";
  return ext === "JPG" ? "JPEG" : ext;
}

function factsOf(file: ResourceFile, thumb: Thumb | undefined): string {
  if (file.sprite) return spriteFacts(file, file.sprite);
  const dims = thumb && thumb.w > 0 ? `${thumb.w} × ${thumb.h}, ` : "";
  return `${kindName(file.path)}, ${dims}${sizeText(file.bytes)}`;
}

/** An SVG's own size: its width and height, else its viewBox's; the browser would say 150 × 150 for one with neither. */
function svgSize(text: string): { w: number; h: number } | null {
  const root = new DOMParser().parseFromString(text, "image/svg+xml").documentElement;
  const w = parseFloat(root.getAttribute("width") ?? "");
  const h = parseFloat(root.getAttribute("height") ?? "");
  if (w > 0 && h > 0) return { w, h };
  const box = (root.getAttribute("viewBox") ?? "").split(/[\s,]+/).map(Number);
  return box.length === 4 && (box[2] ?? 0) > 0 && (box[3] ?? 0) > 0 ? { w: box[2] ?? 0, h: box[3] ?? 0 } : null;
}

/** Changes with the file, also when an import puts another one of the same size in its place. */
const versionOf = (id: string, file: ResourceFile) => `${file.bytes}-${importsOf(id)}`;

/** Each image's thumbnail, read once per version of the file and let go when the gallery closes. */
export function useThumbs(id: string, files: ResourceFile[]) {
  const [thumbs, setThumbs] = useState<Map<string, Thumb>>(new Map());
  const asked = useRef(new Set<string>());
  const urls = useRef<string[]>([]);
  useEffect(() => {
    for (const file of files) {
      const at = `${file.half}:${file.path}:${versionOf(id, file)}`;
      if (kindOf(file.path) !== "image" || asked.current.has(at)) continue;
      asked.current.add(at);
      const show = (url: string, declared: { w: number; h: number } | null) => {
        const img = new Image();
        img.onload = () => setThumbs((t) => new Map(t).set(`${file.half}:${file.path}`, { url, ...(declared ?? { w: img.naturalWidth, h: img.naturalHeight }) }));
        img.onerror = () => setThumbs((t) => new Map(t).set(`${file.half}:${file.path}`, { url, w: 0, h: 0 }));
        img.src = url;
      };
      if (!file.path.toLowerCase().endsWith(".svg")) {
        void commands.resourceFile(id, file.half, file.path).then((result) => {
          if (result.status === "ok") show(fileSrc(result.data, versionOf(id, file)), null);
        });
        continue;
      }
      void commands.readResource(id, file.half, file.path).then((result) => {
        if (result.status === "error") return;
        const url = URL.createObjectURL(new Blob([result.data], { type: "image/svg+xml" }));
        urls.current.push(url);
        show(url, svgSize(result.data));
      });
    }
  }, [id, files]);
  useEffect(() => () => urls.current.forEach((url) => URL.revokeObjectURL(url)), []);
  return thumbs;
}

export function ResourcePreview({ id, file, thumb, size }: { id: string; file: ResourceFile; thumb: Thumb | undefined; size: number }) {
  switch (kindOf(file.path)) {
    case "sprite":
      return file.sprite?.state === "ready" ? <SpritePlayer id={id} half={file.half} sprite={file.sprite} version={versionOf(id, file)} box={size} /> : <span className={styles.dataMark}>{"{ }"}</span>;
    case "image":
      return thumb ? <img className={styles.image} style={{ maxWidth: size, maxHeight: size }} src={thumb.url} alt="" /> : null;
    case "font":
      return <span className={styles.fontMark}>{t("resources.fontSample")}</span>;
    case "data":
      return <span className={styles.dataMark}>{"{ }"}</span>;
  }
}

function FolderIcon() {
  return (
    <svg width="56" height="56" viewBox="0 0 56 56" aria-hidden="true">
      <path d="M6 14a4 4 0 0 1 4-4h12l5 5h19a4 4 0 0 1 4 4v23a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z" style={{ fill: "var(--folder-back)" }} />
      <path d="M6 20h44v22a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z" style={{ fill: "var(--folder-front)" }} />
    </svg>
  );
}

/**
 * The widget's resources as a gallery: one half at a time, in folders. Moving or renaming a file
 * rewrites what the scripts call it, in the editor's unsaved text.
 */
/** A tile is a button, except while its name is being typed, when it holds the text box. */
function Tile({ renaming, className, ...rest }: { renaming: boolean } & ComponentProps<"button">) {
  if (renaming) return <div className={classes(plainClass, className)} {...(rest as ComponentProps<"div">)} />;
  return <button type="button" className={classes(plainClass, className)} {...rest} />;
}

export function ResourceGallery({
  id,
  files,
  shown,
  sides = "both",
  first,
  usedBy,
  onScripts,
  onChanged,
}: {
  id: string;
  files: Files;
  /** Its tab is open, so files dropped on the window come here */
  shown: boolean;
  /** A key set has no host side, so it filters by kind instead */
  sides?: "both" | "keyboard";
  /** The file picked when it opens */
  first?: string;
  /** What uses a file besides the scripts, if anything does */
  usedBy?: (file: ResourceFile) => string | null;
  onScripts: (files: Files) => void;
  onChanged: () => void;
}) {
  const [list, setList] = useState<ResourceList | null>(null);
  const [half, setHalf] = useState<Half>("keyboard");
  const [folder, setFolder] = useState("");
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string | null>(first ?? null);
  const [show, setShow] = useState<Show>("all");
  const [mode, setMode] = useState<GalleryMode>(BROWSING);
  /** The mode as last set, for handlers that run before the gallery draws it */
  const modeRef = useRef<GalleryMode>(BROWSING);
  /** A drag ends in a click on the tile it started on, which mustn't open or pick it */
  const justDragged = useRef(false);
  const [toast, setToast] = useUndoToast();
  const [problem, setProblem] = useState<string | null>(null);
  const filesRef = useRef(files);
  filesRef.current = files;
  const listRef = useRef(list);
  listRef.current = list;

  const toMode = (next: GalleryMode) => {
    modeRef.current = nextMode(modeRef.current, next);
    setMode(next);
  };
  const renaming = mode.kind === "renaming" ? mode : null;
  const naming = mode.kind === "naming" ? mode : null;

  const imports = useImportCount(id);
  useEffect(() => {
    void commands.listResources(id).then((result) => (result.status === "ok" ? setList(result.data) : setProblem(describeLibraryError(result.error))));
  }, [id, imports]);

  const all = useMemo(() => list?.files ?? [], [list]);
  const thumbs = useThumbs(id, all);
  const oneSided = sides === "keyboard";
  const inHalf = all.filter((f) => f.half === half && (show === "all" || showOf(f.path) === show));
  const foldersInHalf = (list?.folders ?? []).filter((f) => f.half === half && (show === "all" || inHalf.some((file) => file.path.startsWith(`${f.path}/`))));
  const prefix = folder ? `${folder}/` : "";
  const searching = query.trim() !== "";
  const shownFiles = searching
    ? inHalf.filter((f) => matchesQuery(query, f.path))
    : inHalf.filter((f) => f.path.startsWith(prefix) && !f.path.slice(prefix.length).includes("/"));
  const shownFolders = searching ? [] : foldersInHalf.filter((f) => f.path.startsWith(prefix) && !f.path.slice(prefix.length).includes("/"));
  const empty = !searching && show === "all" && inHalf.length === 0 && foldersInHalf.length === 0;
  const selected = (searching ? shownFiles : oneSided ? all : inHalf).find((f) => f.path === picked) ?? (oneSided ? null : shownFiles[0]) ?? null;
  const crumbs = [oneSided ? t("resources.root") : halfName(half), ...(folder ? folder.split("/") : [])];

  /** Runs a change, then takes its list as the gallery's and has the editor's types read again. */
  const change = async <T,>(call: Promise<Answer<T>>, listOf: (value: T) => ResourceList): Promise<T | null> => {
    const result = await call;
    if (result.status === "error") {
      setProblem(describeLibraryError(result.error));
      return null;
    }
    setProblem(null);
    setList(listOf(result.data));
    onChanged();
    return result.data;
  };
  const same = (l: ResourceList) => l;

  const applyMoves = (moves: ResourceMove[]) => {
    const rewritten = rewrite(filesRef.current, moves);
    if (rewritten.changed.length > 0) onScripts(rewritten.files);
    return rewritten.changed;
  };

  const move = async (from: { half: Half; path: string }, to: { half: Half; path: string }, how: "moved" | "renamed") => {
    const before = listRef.current?.files ?? [];
    const after = await change(commands.moveResource(id, from.half, from.path, to.half, to.path), same);
    if (!after) return;
    const moves = movesFor(before, after.files, from, to);
    const changed = applyMoves(moves);
    setPicked(to.path);
    const landed = to.half === from.half ? parentOf(to.path) || halfName(to.half) : halfName(to.half);
    setToast({
      text: withScripts(t(`resources.${how}To`, { name: baseName(from.path), to: how === "moved" ? landed : baseName(to.path) }), changed),
      undo: async () => {
        const undone = await change(commands.moveResource(id, to.half, to.path, from.half, from.path), same);
        if (undone) applyMoves(moves.map((m) => ({ from: m.to, to: m.from })));
        setPicked(from.path);
      },
    });
  };

  const commitRename = async () => {
    const current = modeRef.current;
    if (current.kind !== "renaming") return;
    const { path, name } = current;
    toMode(BROWSING);
    if (!name.trim() || name === shownName(path)) return;
    const before = listRef.current?.files ?? [];
    const renamed = await change(commands.renameResource(id, half, path, name), (r) => r.list);
    if (!renamed) return;
    const moves = movesFor(before, renamed.list.files, { half, path }, { half, path: renamed.path });
    const changed = applyMoves(moves);
    setPicked(renamed.path);
    setToast({
      text: withScripts(t("resources.renamedTo", { name: baseName(path), to: baseName(renamed.path) }), changed),
      undo: async () => {
        const undone = await change(commands.moveResource(id, half, renamed.path, half, path), same);
        if (undone) applyMoves(moves.map((m) => ({ from: m.to, to: m.from })));
        setPicked(path);
      },
    });
  };

  const commitFolder = async () => {
    const current = modeRef.current;
    if (current.kind !== "naming") return;
    toMode(BROWSING);
    if (!current.name.trim()) return;
    await change(commands.makeResourceFolder(id, half, folder, current.name), same);
  };

  const remove = async (path: string) => {
    const deleted = await change(commands.deleteResource(id, half, path), (d) => d.list);
    if (!deleted) return;
    setToast({ text: t("resources.deleted", { name: baseName(path) }), undo: async () => void (await change(commands.restoreResource(id, deleted.token), same)) });
  };

  const addFrom = async (sources: string[]) => {
    const others = sources.filter((s) => !GIF.test(s));
    const gifSources = sources.filter((s) => GIF.test(s));
    if (others.length > 0) await change(commands.addResourceFiles(id, half, folder, others), same);
    if (gifSources.length > 0) toMode({ kind: "adding_gifs", folder, half, sources: gifSources });
  };

  const pickFiles = async () => {
    const picked = await commands.pickResourceFiles();
    if (picked.status === "error") return setProblem(describeLibraryError(picked.error));
    await addFrom(picked.data);
  };

  const gifDone = (added: { path: string; list: ResourceList } | null) => {
    if (added) {
      setProblem(null);
      setList(added.list);
      onChanged();
      setPicked(added.path);
    }
    const current = modeRef.current;
    if (current.kind === "adding_gifs") toMode(current.sources.length > 1 ? { ...current, sources: current.sources.slice(1) } : BROWSING);
  };

  const cuttingDone = (made: { path: string; list: ResourceList } | null) => {
    toMode(BROWSING);
    if (!made) return;
    setProblem(null);
    setList(made.list);
    onChanged();
    setPicked(made.path);
  };

  const timingDone = (next: ResourceList | null) => {
    toMode(BROWSING);
    if (!next) return;
    setList(next);
    onChanged();
  };

  const dropping = usePathDrop((paths) => void addFrom(paths), shown && mode.kind === "browsing");

  const startDrag = (event: ReactPointerEvent, path: string, isFolder: boolean) => {
    if (event.button !== 0 || modeRef.current.kind !== "browsing") return;
    toMode({ kind: "dragging", drag: { half, path, folder: isFolder, x: event.clientX, y: event.clientY, moved: false, over: null } });
  };

  const drag = mode.kind === "dragging" ? mode.drag : null;
  useEffect(() => {
    if (!drag) return;
    const startX = drag.x;
    const startY = drag.y;
    const onMove = (e: PointerEvent) => {
      const current = modeRef.current;
      if (current.kind !== "dragging") return;
      const d = current.drag;
      const hit = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-drop-half]");
      const over = hit ? targetOf(hit) : null;
      toMode({ kind: "dragging", drag: { ...d, x: e.clientX, y: e.clientY, moved: d.moved || Math.hypot(e.clientX - startX, e.clientY - startY) > DRAG_START_PX, over } });
    };
    const onUp = () => {
      const current = modeRef.current;
      if (current.kind !== "dragging") return;
      const d = current.drag;
      toMode(BROWSING);
      if (!d.moved) return;
      justDragged.current = true;
      window.setTimeout(() => (justDragged.current = false));
      if (!d.over) return;
      const to = { half: d.over.half, path: joined(d.over.folder, baseName(d.path)) };
      const stays = to.half === d.half && to.path === d.path;
      const inside = d.over.half === d.half && d.folder && (d.over.folder === d.path || d.over.folder.startsWith(`${d.path}/`));
      if (!stays && !inside) void move({ half: d.half, path: d.path }, to, "moved");
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp, { once: true });
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [drag !== null]);

  const dragging = drag?.moved ? drag : null;
  const isOver = (target: Target) => dragging?.over?.half === target.half && dragging.over.folder === target.folder;
  const draggedFile = dragging && !dragging.folder ? all.find((f) => f.half === dragging.half && f.path === dragging.path) : undefined;

  const openTile = (open: () => void) => () => {
    if (!justDragged.current) open();
  };

  const snippet = !selected ? "" : selected.sprite ? `sprite.auto(script.resources.${selected.key})` : `script.resources.${selected.key}`;
  const selectedSprite = selected?.sprite?.state === "ready" ? selected.sprite : null;
  const selectedThumb = selected ? thumbs.get(`${selected.half}:${selected.path}`) : undefined;
  const cuttable = selected && /\.png$/i.test(selected.path) && selectedThumb && selectedThumb.w > 0;
  const cuttingThumb = mode.kind === "cutting" ? thumbs.get(`${mode.file.half}:${mode.file.path}`) : undefined;

  return (
    <div className={styles.gallery} data-sides={sides} data-dragging={dragging ? "" : undefined}>
      <div className={styles.toolbar}>
        <label htmlFor="rg-search" className={styles.hidden}>
          {t("resources.searchResources")}
        </label>
        <Input id="rg-search" type="search" placeholder={t("common.search")} className="h-control-sm rounded-md text-md" style={{ flex: "1 1 200px" }} value={query} onChange={(e) => setQuery(e.target.value)} />
        {oneSided && <Segments compact label={t("resources.show")} options={SHOWS} value={show} onChange={setShow} />}
        {!oneSided && (
          <Segments
            compact
            label={t("resources.show")}
            options={HALVES.map((h) => ({
              value: h.half,
              name: h.name,
              data: { "data-drop-half": h.half, "data-drop-folder": "", "data-over": isOver({ half: h.half, folder: "" }) && h.half !== half ? "" : undefined },
            }))}
            value={half}
            onChange={(next) => {
              setHalf(next);
              setFolder("");
              setPicked(null);
            }}
          />
        )}
        <Button size="sm" onClick={() => void pickFiles()}>
          {t("resources.addFiles")}
        </Button>
      </div>

      <nav aria-label={t("resources.folder")} className={styles.crumbs}>
        {crumbs.map((name, i) => {
          const path = crumbs.slice(1, i + 1).join("/");
          const current = i === crumbs.length - 1;
          return (
            <span key={`${i}:${name}`} className={styles.crumbItem}>
              {i > 0 && (
                <span aria-hidden="true" className={styles.crumbSep}>
                  ›
                </span>
              )}
              <PlainButton
                className={styles.crumb}
                aria-current={current ? "location" : undefined}
                data-drop-half={half}
                data-drop-folder={path}
                data-over={isOver({ half, folder: path }) && !current ? "" : undefined}
                onClick={() => {
                  setFolder(path);
                  setQuery("");
                }}
              >
                {name}
              </PlainButton>
            </span>
          );
        })}
        {!oneSided && <span className={styles.spacer} />}
        {!oneSided && <span className={styles.path}>{`assets/${half}/${prefix}`}</span>}
      </nav>

      <div className={styles.grid}>
        {empty && (
          <div className={styles.empty}>
            <svg width="44" height="44" viewBox="0 0 40 40" aria-hidden="true" fill="none" stroke="currentColor" style={{ color: "var(--faint)" }} strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
              <rect x="6" y="8" width="28" height="24" rx="4" />
              <circle cx="15" cy="16" r="3" />
              <path d="M8 29l9-8 6 5 4-3 7 6" />
            </svg>
            <div className={styles.emptyTitle}>{t("resources.noResourcesYet")}</div>
            <div className={styles.emptyNote}>{t("resources.dropHere")}</div>
            <Button size="sm" onClick={() => void pickFiles()}>
              {t("resources.addFiles")}
            </Button>
          </div>
        )}
        {searching && shownFiles.length === 0 && <div className={styles.noMatch}>{t("resources.nothingMatches", { query: query.trim() })}</div>}

        {naming && (
          <div className={styles.tile} data-active="">
            <span className={styles.well}>
              <FolderIcon />
            </span>
            <RenameField value={naming.name} label={t("resources.folderName")} onChange={(name) => toMode({ kind: "naming", name })} onDone={(keep) => (keep ? void commitFolder() : toMode(BROWSING))} />
          </div>
        )}

        {shownFolders.map((f) => {
          const renamingThis = renaming?.path === f.path;
          return (
          <Tile
            renaming={renamingThis}
            className={styles.tile}
            key={f.path}
            aria-label={t("resources.folderNamed", { name: baseName(f.path) })}
            data-drop-half={half}
            data-drop-folder={f.path}
            data-over={isOver({ half, folder: f.path }) && dragging?.path !== f.path ? "" : undefined}
            data-dragged={dragging?.path === f.path && dragging.half === half ? "" : undefined}
            onPointerDown={(e: ReactPointerEvent) => startDrag(e, f.path, true)}
            onClick={openTile(() => setFolder(f.path))}
          >
            {isOver({ half, folder: f.path }) && dragging?.path !== f.path && <span className={styles.moveHere}>{t("resources.moveHere")}</span>}
            <span className={styles.well}>
              <FolderIcon />
            </span>
            {renaming?.path === f.path ? (
              <RenameField value={renaming.name} label={t("common.name")} onChange={(name) => toMode({ kind: "renaming", path: f.path, name })} onDone={(keep) => (keep ? void commitRename() : toMode(BROWSING))} />
            ) : (
              <span className={styles.folderName}>
                <span className={styles.name}>{baseName(f.path)}</span>
                <span className={styles.count}>{(oneSided ? String : countText)(inHalf.filter((x) => x.path.startsWith(`${f.path}/`)).length)}</span>
              </span>
            )}
          </Tile>
          );
        })}

        {shownFiles.map((f) => {
          const renamingThis = renaming?.path === f.path;
          return (
          <Tile
            renaming={renamingThis}
            className={styles.tile}
            key={f.path}
            aria-label={f.path}
            aria-pressed={renamingThis ? undefined : f.path === selected?.path}
            data-active={f.path === selected?.path ? "" : undefined}
            data-dragged={dragging?.path === f.path && dragging.half === half ? "" : undefined}
            onPointerDown={(e: ReactPointerEvent) => startDrag(e, f.path, false)}
            onClick={openTile(() => setPicked(f.path))}
          >
            <span className={styles.well}>
              <ResourcePreview id={id} file={f} thumb={thumbs.get(`${f.half}:${f.path}`)} size={64} />
            </span>
            {renaming?.path === f.path ? (
              <RenameField value={renaming.name} label={t("common.name")} onChange={(name) => toMode({ kind: "renaming", path: f.path, name })} onDone={(keep) => (keep ? void commitRename() : toMode(BROWSING))} />
            ) : (
              <span className={styles.name}>{shownName(f.path)}</span>
            )}
          </Tile>
          );
        })}

        {!empty && !searching && !naming && (
          <PlainButton className={styles.newFolder} onClick={() => toMode({ kind: "naming", name: t("resources.newFolderName") })}>
            <span aria-hidden="true" className={styles.plus}>
              +
            </span>
            {t("resources.newFolder")}
          </PlainButton>
        )}

        {dropping && (
          <div className={styles.dropping}>
            <svg width="40" height="40" viewBox="0 0 40 40" aria-hidden="true" fill="none" stroke="currentColor" style={{ color: "var(--accent)" }} strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round">
              <path d="M20 6v20M12 18l8 8 8-8M8 32h24" />
            </svg>
            <div className={styles.droppingTitle}>{t("resources.addTo", { folder: folder ? baseName(folder) : halfName(half) })}</div>
            <div className={styles.droppingPath}>{`assets/${half}/${prefix}`}</div>
            <div className={styles.chips}>
              {dropping.map((p) => (
                <span key={p} className={styles.chip}>
                  {p.split(/[\\/]/).pop()}
                </span>
              ))}
            </div>
          </div>
        )}

        <Toast toast={toast} onClose={() => setToast(null)} bottom={14} />
      </div>

      {problem && (
        <div role="alert" className={styles.problem}>
          {problem}
        </div>
      )}
      {list && list.problems.length > 0 && (
        <div className={styles.problem}>
          {list.problems.map((p) => (
            <div key={p.file}>{describeGalleryProblem(p)}</div>
          ))}
        </div>
      )}

      {selected && !empty && (
        <div className={styles.drawer} aria-label={t("resources.selectedResource")}>
          <span className={styles.drawerThumb}>
            <ResourcePreview id={id} file={selected} thumb={thumbs.get(`${selected.half}:${selected.path}`)} size={oneSided ? 36 : 56} />
          </span>
          <div className={styles.drawerText}>
            <div className={styles.drawerHead}>
              <span className={styles.drawerName}>{selected.sprite ? selected.path.slice(0, -SHEET_SUFFIX.length) : oneSided ? withoutExtension(selected.path) : selected.path}</span>
              <span className={styles.facts}>{oneSided && !selected.sprite ? kindName(selected.path) : factsOf(selected, thumbs.get(`${selected.half}:${selected.path}`))}</span>
            </div>
            <code className={styles.snippet}>{snippet}</code>
            <span className={styles.facts}>{usedBy?.(selected) ?? usageLine(usages(files, selected))}</span>
          </div>
          <div className={styles.drawerActions}>
            {cuttable && (
              <Button variant="primary" size="sm" onClick={() => toMode({ kind: "cutting", file: selected })}>
                {t("resources.useAsSprite")}
              </Button>
            )}
            {selectedSprite && (
              <Button variant="primary" size="sm" onClick={() => toMode({ kind: "timing", file: selected })}>
                {t("resources.editTiming")}
              </Button>
            )}
            <Button size="sm" onClick={() => void navigator.clipboard.writeText(snippet)}>
              {t("resources.copy")}
            </Button>
            <Button size="sm" onClick={() => toMode({ kind: "renaming", path: selected.path, name: shownName(selected.path) })}>
              {t("common.rename")}
            </Button>
            <Button variant="danger" size="sm" onClick={() => void remove(selected.path)}>
              {t("common.delete")}
            </Button>
          </div>
        </div>
      )}

      {dragging && (
        <div className={styles.ghost} style={{ left: dragging.x + GHOST_OFFSET_PX, top: dragging.y + GHOST_OFFSET_PX }} aria-hidden="true">
          <span className={styles.ghostWell}>{draggedFile ? <ResourcePreview id={id} file={draggedFile} thumb={thumbs.get(`${draggedFile.half}:${draggedFile.path}`)} size={48} /> : <FolderIcon />}</span>
          <div className={styles.ghostName}>{shownName(dragging.path)}</div>
        </div>
      )}

      {mode.kind === "adding_gifs" && (
        <AddGifDialog key={`${mode.half}:${mode.folder}:${mode.sources[0]}`} id={id} half={mode.half} folder={mode.folder} source={mode.sources[0] ?? ""} onDone={gifDone} />
      )}
      {mode.kind === "cutting" && cuttingThumb && <UseAsSpriteDialog id={id} file={mode.file} picture={cuttingThumb} onDone={cuttingDone} />}
      {mode.kind === "timing" && mode.file.sprite?.state === "ready" && <TimingDialog id={id} file={mode.file} sprite={mode.file.sprite} version={versionOf(id, mode.file)} onDone={timingDone} />}
    </div>
  );
}

const countText = (count: number) => t("resources.files", { count });

/** What a move did, and the script lines it changed, if any. */
const withScripts = (done: string, changed: { script: string; lines: number }[]) => (changed.length === 0 ? done : t("resources.andScripts", { done, scripts: changedLine(changed) }));

/** A name being typed in a tile: Enter keeps it, Escape or leaving drops it. */
function RenameField({ value, label, onChange, onDone }: { value: string; label: string; onChange: (value: string) => void; onDone: (keep: boolean) => void }) {
  const field = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  const finish = (keep: boolean) => {
    if (done.current) return;
    done.current = true;
    onDone(keep);
  };
  useEffect(() => {
    const input = field.current;
    if (!input) return;
    input.focus();
    const dot = input.value.lastIndexOf(".");
    input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
  }, []);
  return (
    <input
      className={styles.nameField}
      ref={field}
      type="text"
      aria-label={label}
      value={value}
      spellCheck={false}
      onChange={(e) => onChange(e.target.value)}
      onClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      onBlur={() => finish(true)}
    />
  );
}
