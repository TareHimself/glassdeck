import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { BackgroundSummary, Value, WidgetSummary } from "../bindings";
import { pngUrl, useLivePackageCanvas, useStill, useStreamSnapshot, useStreamVideo, useVideoSource, useWidgetPreview, type LiveStatus, type Thumbnail } from "../previews";
import { classes } from "../ui";
import { CanvasIcon, ImageIcon, VideoIcon } from "./backgroundKinds";
import { PreviewBadge, PreviewProblem } from "./PreviewBadge";
import styles from "./Thumbs.module.css";
import { t } from "../texts";

type Values = { [key: string]: Value };

/**
 * What shows while a live view runs: on a card, the previewing badge; elsewhere, a small spinner until
 * its first frame, or a warning sign when it can't run.
 */
function LiveIndicator({ badge, status }: { badge: boolean; status: LiveStatus }) {
  if (badge) return <PreviewBadge status={status} />;
  if (status.state === "broken") return <PreviewProblem reason={status.reason} className={styles.problem} />;
  return status.state === "playing" ? null : <span className={styles.spinner} role="status" aria-label={t("library.loadingTheLivePreview")} />;
}

const PLAYING: LiveStatus = { state: "playing" };
const STARTING: LiveStatus = { state: "starting" };

export function Ring() {
  return (
    <span className={styles.loading} role="status" aria-label={t("library.loadingTheThumbnail")}>
      <svg className={styles.ring} viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="var(--accent-soft)" strokeWidth="1.8">
        <circle cx="11" cy="11" r="9" opacity="0.18" />
        <path d="M11 2a9 9 0 0 1 9 9" strokeLinecap="round" />
      </svg>
    </span>
  );
}

const KIND_ICONS = { canvas: CanvasIcon, video: VideoIcon, image: ImageIcon };

/** A background's kind, where there's no picture of it. */
export function KindIcon({ kind }: { kind: BackgroundSummary["kind"] }) {
  const Icon = KIND_ICONS[kind];
  return (
    <span className={styles.kind}>
      <Icon />
    </span>
  );
}

export function ThumbnailProblem({ reason, badge }: { reason: string; badge: boolean }) {
  return <PreviewProblem reason={reason} label={t("library.noThumbnail")} className={badge ? undefined : styles.problem} />;
}

/** Whether a thumbnail that was still loading when this was mounted should fade in, which it does once. */
function useFadeIn(thumbnail: Thumbnail) {
  const [fade, setFade] = useState(thumbnail.state !== "ready");
  return { "data-fade": fade || undefined, onAnimationEnd: () => setFade(false) };
}

type FrameProps = { background: Pick<BackgroundSummary, "id" | "preview">; live: boolean; badge: boolean; quiet: boolean; covered?: boolean };

/**
 * A background's still, or what there is instead: a ring while it loads, or its kind's icon if it
 * can't be drawn, with a warning unless the live view shows its own, or it's `quiet`.
 */
function StillLayer({ kind, thumbnail, live, badge, quiet, covered }: { kind: BackgroundSummary["kind"]; thumbnail: Thumbnail; live: boolean; badge: boolean; quiet: boolean; covered: boolean }) {
  const fadeIn = useFadeIn(thumbnail);
  if (covered) return null;
  switch (thumbnail.state) {
    case "loading":
      return <Ring />;
    case "ready":
      return <img className={styles.fill} alt="" src={thumbnail.src} {...fadeIn} />;
    case "failed":
      return (
        <>
          <KindIcon kind={kind} />
          {!live && !quiet && <ThumbnailProblem reason={thumbnail.reason} badge={badge} />}
        </>
      );
  }
}

/** The thumbnail's ring already says it's loading, so a live view that's starting doesn't add another. */
function showsLive(thumbnail: Thumbnail, status: LiveStatus): boolean {
  return !(thumbnail.state === "loading" && status.state === "starting");
}

/** The canvas drawn live in WebGL, in place of its still from its first frame. */
function LiveCanvasLayer({ id, thumbnail, values, badge }: { id: string; thumbnail: Thumbnail; values?: Values; badge: boolean }) {
  const { ref, status, drawing } = useLivePackageCanvas(id, values);
  return (
    <>
      <StillLayer kind="canvas" thumbnail={thumbnail} live badge={badge} quiet={false} covered={drawing} />
      <canvas ref={ref} className={classes(styles.fill, styles.live)} data-hidden={!drawing || undefined} />
      {showsLive(thumbnail, status) && <LiveIndicator badge={badge} status={status} />}
    </>
  );
}

function CanvasFrame({ background, live, values, badge, quiet }: FrameProps & { values?: Values }) {
  const thumbnail = useStill(background.id, background.preview);
  if (live) return <LiveCanvasLayer id={background.id} thumbnail={thumbnail} values={values} badge={badge} />;
  return <StillLayer kind="canvas" thumbnail={thumbnail} live={false} badge={badge} quiet={quiet} covered={false} />;
}

/** A picture doesn't move, so its still is all there is to show. */
function ImageFrame({ background, badge, quiet }: Pick<FrameProps, "background" | "badge" | "quiet">) {
  return <StillLayer kind="image" thumbnail={useStill(background.id, background.preview)} live={false} badge={badge} quiet={quiet} covered={false} />;
}

function VideoFrame({ background, live, badge, quiet, covered = false }: FrameProps) {
  const source = useVideoSource(background.id);
  const thumbnail = useStill(background.id, background.preview);
  const video = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  useEffect(() => {
    const element = video.current;
    if (!element) return;
    if (live) {
      element.play().catch((e: unknown) => {
        if (!(e instanceof DOMException && e.name === "AbortError")) console.error("playing a video thumbnail", e);
      });
    } else {
      element.pause();
      element.currentTime = 0;
      setPlaying(false);
    }
  }, [live, source]);
  const status: LiveStatus = playing ? PLAYING : !source && thumbnail.state === "failed" ? { state: "broken", reason: thumbnail.reason } : STARTING;
  return (
    <>
      <StillLayer kind="video" thumbnail={thumbnail} live={live} badge={badge} quiet={quiet} covered={covered || (live && playing)} />
      {source && (
        <video
          ref={video}
          className={classes(styles.fill, styles.live)}
          data-hidden={!(live && playing) || undefined}
          src={source.src}
          muted
          loop
          playsInline
          preload="metadata"
          onPlaying={() => setPlaying(true)}
        />
      )}
      {live && showsLive(thumbnail, status) && <LiveIndicator badge={badge} status={status} />}
    </>
  );
}

/**
 * A background as its still (see `StillLayer`), playing in its place while `live`.
 * `badge`: a card shows the previewing badge while it plays, rather than a spinner. `quiet`: something
 * else already says what's wrong, so its still has no warning.
 */
export function BackgroundThumb({
  background,
  live = false,
  badge = false,
  quiet = false,
  covered = false,
  values,
  className,
  children,
}: {
  background: Pick<BackgroundSummary, "id" | "kind" | "preview">;
  live?: boolean;
  badge?: boolean;
  quiet?: boolean;
  /** `children` hide the still, as a video's conversion progress does */
  covered?: boolean;
  values?: Values;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <div className={classes(styles.background, className)}>
      {background.kind === "canvas" && <CanvasFrame key={background.id} background={background} live={live} values={values} badge={badge} quiet={quiet} />}
      {background.kind === "video" && <VideoFrame key={background.id} background={background} live={live} badge={badge} quiet={quiet} covered={covered} />}
      {background.kind === "image" && <ImageFrame key={background.id} background={background} badge={badge} quiet={quiet} />}
      {children}
    </div>
  );
}

/** A stream playing live, or snapshots of it until the first frame decodes or whenever it drops. */
export function StreamLayer({ name, className }: { name: string; className?: string }) {
  const { ref, playing } = useStreamVideo(name);
  const snapshot = useStreamSnapshot(name, !playing);
  return (
    <>
      {snapshot && !playing && <img className={className} alt={t("library.streamNow", { name })} src={snapshot} />}
      <video ref={ref} className={classes(className, styles.live)} data-hidden={!playing || undefined} aria-label={t("library.streamLive", { name })} muted autoPlay playsInline />
    </>
  );
}

/**
 * A widget at its size on a sample background, as its still, or running in its place while `live` (see
 * `BackgroundThumb` for `badge` and `quiet`). Until it has either, its shape loads, or has a warning, with nothing behind it.
 */
export function WidgetThumb({
  widget,
  live = false,
  badge = false,
  quiet = false,
  className,
  children,
}: {
  widget: Pick<WidgetSummary, "id" | "title" | "sizing" | "preview">;
  live?: boolean;
  badge?: boolean;
  quiet?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  const { w, h } = widget.sizing.size;
  const preview = useWidgetPreview(live ? widget.id : null, widget.sizing.size);
  const thumbnail = useStill(widget.id, widget.preview);
  const fadeIn = useFadeIn(thumbnail);
  const liveSrc = live && preview.state === "playing" ? pngUrl(preview.png) : null;
  const status: LiveStatus = preview.state === "playing" ? PLAYING : preview;
  const drawn = liveSrc !== null || thumbnail.state === "ready";
  return (
    <div className={classes(styles.stage, className)}>
      {drawn && <div className={styles.backdrop} {...fadeIn} />}
      <div className={styles.footprint} data-empty={!drawn || undefined} style={{ "--w": w, "--h": h } as CSSProperties}>
        {liveSrc ? (
          <img className={classes(styles.fill, styles.live)} alt={widget.title} src={liveSrc} />
        ) : (
          thumbnail.state === "ready" && <img className={styles.fill} alt={widget.title} src={thumbnail.src} {...fadeIn} />
        )}
        {!liveSrc && thumbnail.state === "loading" && <Ring />}
        {live && !badge && showsLive(thumbnail, status) && <LiveIndicator badge={false} status={status} />}
      </div>
      {!live && !quiet && thumbnail.state === "failed" && <ThumbnailProblem reason={thumbnail.reason} badge={badge} />}
      {live && badge && showsLive(thumbnail, status) && <PreviewBadge status={status} />}
      {children}
    </div>
  );
}
export const thumbClass = { small: styles.small };
