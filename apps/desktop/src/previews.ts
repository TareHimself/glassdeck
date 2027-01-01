import { convertFileSrc } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { CanvasRenderer } from "./canvasRenderer";
import { BUILT_IN_BACKGROUND, commands, events, type CanvasChange, type Dims, type PreviewRun, type SourceFile, type Still, type Value, type Watching } from "./bindings";
import { describeLibraryError } from "./libraryErrors";
import { t } from "./texts";

type Values = { [key: string]: Value };

/** What's been heard about a package's still, which is newer than its summary. */
type StillNews = { state: "ready"; still: Still } | { state: "converting" } | { state: "failed"; reason: string };

export const CONVERSION_FAILED = t("media.conversionFailed");
const PREVIEW_FAILED = t("errors.previewFailed");

const useStillNews = create<{ [id: string]: StillNews | undefined }>(() => ({}));
const requested = new Set<string>();
let listeningForStills = false;

function listenForStills() {
  if (listeningForStills) return;
  listeningForStills = true;
  const news = (id: string) => useStillNews.getState()[id];
  void events.stillUpdate.listen(({ payload }) => {
    // A video has no still until it's converted, which isn't a failure.
    if (payload.state === "failed" && news(payload.id)?.state === "converting") return;
    useStillNews.setState({ [payload.id]: payload.state === "ready" ? payload : { state: "failed", reason: PREVIEW_FAILED } });
  });
  void events.videoUpdate.listen(({ payload: { id, state } }) => {
    if (state === null) {
      useStillNews.setState({ [id]: undefined });
      void commands.requestStill(id);
    } else if (state.state === "failed") {
      useStillNews.setState({ [id]: { state: "failed", reason: CONVERSION_FAILED } });
    } else if (news(id)?.state !== "converting") {
      useStillNews.setState({ [id]: { state: "converting" } });
    }
  });
}

/** Where the webview loads a file the app allowed it to, fresh for each `version`. One already inline as a data URL is used as it is. */
export function fileSrc(path: string, version?: number | string): string {
  if (path.startsWith("data:")) return path;
  const src = convertFileSrc(path);
  return version === undefined ? src : `${src}?v=${version}`;
}

/** Where the webview loads a still from. */
function stillSrc(still: Still): string {
  return fileSrc(still.path, still.stamp);
}

export type Thumbnail = { state: "loading" } | { state: "ready"; src: string } | { state: "failed"; reason: string };

/** The package's still: the freshest one known, asked for once when there's none yet. */
export function useStill(id: string, fromSummary: Still | null | undefined): Thumbnail {
  listenForStills();
  const news = useStillNews((s) => s[id]);
  const still = news?.state === "ready" ? news.still : (fromSummary ?? null);
  useEffect(() => {
    if (still || requested.has(id)) return;
    requested.add(id);
    void commands.requestStill(id);
  }, [id, still]);
  if (still) return { state: "ready", src: stillSrc(still) };
  return news?.state === "failed" ? news : { state: "loading" };
}

export const jpegUrl = (base64: string) => `data:image/jpeg;base64,${base64}`;
export const pngUrl = (base64: string) => `data:image/png;base64,${base64}`;

/** Rejects with why the canvas can't be read, as the user is told. */
async function canvasFiles(id: string): Promise<SourceFile[]> {
  if (id === BUILT_IN_BACKGROUND) return commands.canvasTemplate();
  const read = await commands.readCanvas(id);
  if (read.status === "error") throw new Error(describeLibraryError(read.error));
  return read.data.files;
}

const reasonOf = (e: unknown) => (e instanceof Error ? e.message : String(e));

let lastRun = 0;

/** A fresh id for one start of a preview; the preview stamps everything that start produces with it. */
export function nextPreviewRun(): PreviewRun {
  lastRun += 1;
  return lastRun;
}

/**
 * There is one canvas preview. Whoever claimed it last owns it and hears only its own runs; when they
 * let go, the claim before theirs starts again. This lets a picker or a dialog preview a canvas over
 * the Overview's background, and an editor take it over entirely.
 */
export type CanvasClaim = {
  /** Draws these files: a new run, started now if this claim owns the preview, or when it next does. `id` is the library's canvas, if they're its files. */
  show: (files: SourceFile[], values: Values, id: string | null) => void;
  /** New option values for the run `show` started, which keeps running. Before any `show`, there's no run to change. */
  options: (values: Values) => void;
  release: () => void;
};

type Wanted = { files: SourceFile[]; values: Values; id: string | null };
type Claim = { onChange: (change: CanvasChange) => void; run: PreviewRun | null; wanted: Wanted | null };
const claims: Claim[] = [];
let listening: Promise<() => void> | null = null;

function startOwner() {
  const owner = claims.at(-1);
  if (!owner?.wanted) {
    void commands.stopCanvas();
    return;
  }
  listening ??= events.canvasUpdate.listen(({ payload }) => {
    const current = claims.at(-1);
    if (current && payload.run === current.run) current.onChange(payload.change);
  });
  const run = nextPreviewRun();
  owner.run = run;
  commands.previewCanvas(owner.wanted.id, owner.wanted.files, owner.wanted.values, run).catch((e: unknown) => {
    logCanvasFailure(owner.wanted?.id ?? null, e);
    if (claims.at(-1) === owner && owner.run === run) owner.onChange({ state: "failed", error: { file: null, line: null, message: reasonOf(e), syntax: false } });
  });
}

/** The app log is the app's other side, so it's told. */
const logCanvasFailure = (id: string | null, e: unknown) => void commands.canvasPreviewFailed(id, reasonOf(e));

function claimCanvas(onChange: (change: CanvasChange) => void): CanvasClaim {
  const claim: Claim = { onChange, run: null, wanted: null };
  claims.push(claim);
  startOwner();
  return {
    show: (files, values, id) => {
      claim.wanted = { files, values, id };
      if (claims.at(-1) === claim) startOwner();
    },
    options: (values) => {
      if (!claim.wanted) return;
      claim.wanted = { ...claim.wanted, values };
      if (claims.at(-1) === claim) void commands.canvasOptions(values);
    },
    release: () => {
      const owned = claims.at(-1) === claim;
      claims.splice(claims.indexOf(claim), 1);
      if (owned) startOwner();
    },
  };
}

/** A live preview: waiting for its first frame, showing frames, or stopped because the package is broken. */
export type LiveStatus = { state: "starting" } | { state: "playing" } | { state: "broken"; reason: string };

const STARTING = { state: "starting" } as const;
const PLAYING = { state: "playing" } as const;
const broken = (reason: string) => ({ state: "broken", reason }) as const;
const BROKEN = broken(PREVIEW_FAILED);

/**
 * A `<canvas>` (give it `ref`) drawing whatever `show` gets, live, through the one canvas preview: the
 * shader runs here in WebGL2, and the app's side runs `keyboard.luau` and sends each frame's inputs.
 * `status` is playing from the first frame, and broken when the run can't start or stops on an error.
 * `onChange` also hears every change (for an editor's log, inputs and clock).
 */
export function useLiveCanvas(onChange?: (change: CanvasChange) => void) {
  const [element, setElement] = useState<HTMLCanvasElement | null>(null);
  const [status, setStatus] = useState<LiveStatus>(STARTING);
  const listener = useRef(onChange);
  listener.current = onChange;
  const claim = useRef<CanvasClaim | null>(null);
  const wanted = useRef<Wanted | null>(null);

  useEffect(() => {
    if (!element) return;
    const report = (text: string) => listener.current?.({ state: "log", source: "keyboard", level: "error", text });
    const fail = (e: unknown) => {
      logCanvasFailure(wanted.current?.id ?? null, e);
      report(reasonOf(e));
      setStatus(BROKEN);
    };
    let alive = true;
    let own: CanvasClaim | null = null;
    let renderer: CanvasRenderer | null = null;
    CanvasRenderer.create(element).then(
      (created) => {
        if (!alive) {
          created.dispose();
          return;
        }
        renderer = created;
        own = claimCanvas((change) => {
          try {
            if (change.state === "program") created.useProgram(change);
            if (change.state === "frame") {
              created.frame({ time: change.time ?? 0, delta: change.delta ?? 0, index: change.index, inputs: change.inputs });
              setStatus(PLAYING);
            }
            if (change.state === "cleared") created.clear();
            if (change.state === "failed") setStatus(BROKEN);
            // A held edit keeps the last working run, unless there is none yet
            if (change.state === "held") setStatus((s) => (s.state === "playing" ? s : BROKEN));
          } catch (e) {
            fail(e);
          }
          listener.current?.(change);
        });
        claim.current = own;
        if (wanted.current) own.show(wanted.current.files, wanted.current.values, wanted.current.id);
      },
      (e: unknown) => alive && fail(e),
    );
    return () => {
      alive = false;
      if (own) {
        own.release();
        if (claim.current === own) claim.current = null;
      }
      renderer?.dispose();
      setStatus(STARTING);
    };
  }, [element]);

  const show = useCallback((files: SourceFile[], values: Values, id: string | null = null) => {
    wanted.current = { files, values, id };
    setStatus((s) => (s.state === "broken" ? STARTING : s));
    claim.current?.show(files, values, id);
  }, []);

  const options = useCallback((values: Values) => {
    if (wanted.current) wanted.current = { ...wanted.current, values };
    claim.current?.options(values);
  }, []);

  const fail = useCallback((reason: string) => setStatus(broken(reason)), []);

  return { ref: setElement, status, drawing: status.state === "playing", show, options, fail };
}

/** The canvas `id` drawn live into a `<canvas>`, while mounted. */
export function useLivePackageCanvas(id: string, values: Values = {}) {
  const live = useLiveCanvas();
  const latestValues = useRef(values);
  latestValues.current = values;
  const valuesKey = JSON.stringify(values);
  const { show, options, fail } = live;
  useEffect(() => {
    let alive = true;
    canvasFiles(id).then(
      (files) => alive && show(files, latestValues.current, id),
      (e: unknown) => {
        console.error(`reading the canvas ${id}:`, e);
        if (alive) fail(reasonOf(e));
      },
    );
    return () => {
      alive = false;
    };
  }, [id, show, fail]);
  useEffect(() => {
    options(latestValues.current);
  }, [valuesKey, options]);
  return live;
}

/** A widget preview: its latest frame once playing, as base64 PNG. */
export type WidgetLive = { state: "starting" } | { state: "playing"; png: string } | { state: "broken"; reason: string };

/** The widget `id` running alone at `size`, while `id` isn't null. */
export function useWidgetPreview(id: string | null, size: Dims): WidgetLive {
  const [live, setLive] = useState<WidgetLive>(STARTING);
  useEffect(() => {
    setLive(STARTING);
    if (id === null) return;
    const run = nextPreviewRun();
    const listening = events.previewUpdate.listen(({ payload }) => {
      if (payload.run !== run) return;
      const change = payload.change;
      if (change.state === "frame") setLive({ state: "playing", png: change.png });
      if (change.state === "failed") setLive(BROKEN);
      if (change.state === "held") setLive((l) => (l.state === "playing" ? l : BROKEN));
    });
    void commands.previewWidget(id, [], size, {}, run).then((result) => {
      if (result.status === "error") setLive(broken(describeLibraryError(result.error)));
    });
    return () => {
      void listening.then((unlisten) => unlisten());
      void commands.stopPreview(run);
    };
  }, [id, size.w, size.h]);
  return live;
}

export type VideoSource = { src: string; poster: string | null };

/** The video background `id`'s converted file and still, while `id` isn't null. */
export function useVideoSource(id: string | null): VideoSource | null {
  const [source, setSource] = useState<VideoSource | null>(null);
  useEffect(() => {
    setSource(null);
    if (id === null) return;
    let current = true;
    void commands.readVideo(id).then((r) => {
      const video = r.status === "ok" ? r.data.video : null;
      if (!current || !video) return;
      setSource({ src: convertFileSrc(video.path), poster: video.preview && jpegUrl(video.preview) });
    });
    return () => {
      current = false;
    };
  }, [id]);
  return source;
}

/** How often a chosen stream's snapshot is refreshed while the preview shows it. */
const SNAPSHOT_EVERY_MS = 1000;

/**
 * What the stream `name`'s monitor shows, about once a second, while `name` isn't null: the keyboard
 * preview of a stream, which overrides the background whenever it's attached. Each snapshot is asked
 * for only after the last one arrived, so a slow capture never piles requests up.
 */
export function useStreamSnapshot(name: string | null, refresh = true): string | null {
  const [snapshot, setSnapshot] = useState<string | null>(null);
  useEffect(() => setSnapshot(null), [name]);
  useEffect(() => {
    if (!name || !refresh) return;
    let alive = true;
    let timer = 0;
    const take = async () => {
      const result = await commands.streamSnapshot(name);
      if (!alive) return;
      if (result.status === "ok") setSnapshot(jpegUrl(result.data));
      else console.warn(`no snapshot of ${name}:`, result.error);
      timer = window.setTimeout(() => void take(), SNAPSHOT_EVERY_MS);
    };
    void take();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [name, refresh]);
  return snapshot;
}

/**
 * A stream playing live in a `<video>`, watched over WebRTC from glassdeckd (WHEP). `playing` turns
 * true on its first decoded frame and false again if the connection drops.
 */
export function useStreamVideo(name: string | null) {
  const ref = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  useEffect(() => {
    setPlaying(false);
    const video = ref.current;
    if (!name || !video) return;
    const connection = new RTCPeerConnection();
    let watching: Watching | null = null;
    let ended = false;
    connection.addTransceiver("video", { direction: "recvonly" });
    connection.ontrack = (e) => (video.srcObject = new MediaStream([e.track]));
    connection.oniceconnectionstatechange = () => {
      if (["disconnected", "failed", "closed"].includes(connection.iceConnectionState)) setPlaying(false);
    };
    const onPlaying = () => setPlaying(true);
    video.addEventListener("playing", onPlaying);
    const start = async () => {
      await connection.setLocalDescription(await connection.createOffer());
      const offer = connection.localDescription?.sdp;
      if (!offer) throw new Error("no offer");
      const result = await commands.watchStream(name, offer);
      if (result.status !== "ok") throw new Error(JSON.stringify(result.error));
      watching = result.data;
      if (ended) return stopWatching(watching);
      await connection.setRemoteDescription({ type: "answer", sdp: watching.answer });
    };
    start().catch((e: unknown) => console.error(`watching ${name}:`, e));
    return () => {
      ended = true;
      video.removeEventListener("playing", onPlaying);
      connection.close();
      video.srcObject = null;
      if (watching) stopWatching(watching);
    };
  }, [name]);
  return { ref, playing };
}

function stopWatching({ stream, session }: Watching) {
  void commands.stopWatching(stream, session).then((result) => {
    if (result.status !== "ok") console.error(`ending the ${stream} session:`, result.error);
  });
}
