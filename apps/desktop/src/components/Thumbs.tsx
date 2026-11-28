import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { BackgroundSummary, Value, WidgetSummary } from "../bindings";
import { pngUrl, useLivePackageCanvas, useStill, useStreamSnapshot, useStreamVideo, useVideoSource, useWidgetPreview, type LiveStatus } from "../previews";
import { classes } from "./classes";
import { PreviewBadge, PreviewProblem } from "./PreviewBadge";
import styles from "./Thumbs.module.css";

type Values = { [key: string]: Value };

/**
 * What shows while a live view runs: on a card, the previewing badge; elsewhere, a small spinner until
 * its first frame, or a warning sign when it can't run.
 */
function LiveIndicator({ badge, status }: { badge: boolean; status: LiveStatus }) {
  if (badge) return <PreviewBadge status={status} />;
  if (status.state === "broken") return <PreviewProblem reason={status.reason} className={styles.problem} />;
  return status.state === "playing" ? null : <span className={styles.spinner} role="status" aria-label="Loading the live preview" />;
}

const PLAYING: LiveStatus = { state: "playing" };
const STARTING: LiveStatus = { state: "starting" };

/** The canvas drawn live in WebGL, in place of its still from its first frame. */
function LiveCanvasLayer({ id, still, values, badge }: { id: string; still: string | null; values?: Values; badge: boolean }) {
  const { ref, status, drawing } = useLivePackageCanvas(id, values);
  return (
    <>
      {still && !drawing && <img className={styles.fill} alt="" src={still} />}
      <canvas ref={ref} className={classes(styles.fill, styles.live)} data-hidden={!drawing || undefined} />
      <LiveIndicator badge={badge} status={status} />
    </>
  );
}

type FrameProps = { background: Pick<BackgroundSummary, "id" | "preview">; live: boolean; badge: boolean };

function CanvasFrame({ background, live, values, badge }: FrameProps & { values?: Values }) {
  const still = useStill(background.id, background.preview);
  if (live) return <LiveCanvasLayer id={background.id} still={still} values={values} badge={badge} />;
  return still && <img className={styles.fill} alt="" src={still} />;
}

/** A picture doesn't move, so its still is all there is to show. */
function ImageFrame({ background }: Pick<FrameProps, "background">) {
  const still = useStill(background.id, background.preview);
  return still && <img className={styles.fill} alt="" src={still} />;
}

function VideoFrame({ background, live, badge }: FrameProps) {
  const source = useVideoSource(background.id);
  const still = useStill(background.id, background.preview);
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
  return (
    <>
      {still && !(live && playing) && <img className={styles.fill} alt="" src={still} />}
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
      {live && <LiveIndicator badge={badge} status={playing ? PLAYING : STARTING} />}
    </>
  );
}

/**
 * A background as its still, playing in its place while `live`; its kind's pattern until it has a still.
 * `badge`: a card shows the previewing badge while it plays, rather than a spinner.
 */
export function BackgroundThumb({
  background,
  live = false,
  badge = false,
  values,
  className,
  children,
}: {
  background: Pick<BackgroundSummary, "id" | "kind" | "preview">;
  live?: boolean;
  badge?: boolean;
  values?: Values;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <div className={classes(styles.background, className)} data-kind={background.kind}>
      {background.kind === "canvas" && <CanvasFrame background={background} live={live} values={values} badge={badge} />}
      {background.kind === "video" && <VideoFrame background={background} live={live} badge={badge} />}
      {background.kind === "image" && <ImageFrame background={background} />}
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
      {snapshot && !playing && <img className={className} alt={`${name} now`} src={snapshot} />}
      <video ref={ref} className={classes(className, styles.live)} data-hidden={!playing || undefined} aria-label={`${name} live`} muted autoPlay playsInline />
    </>
  );
}

/** A widget at its size on a sample background, as its still, or running in its place while `live` (see `BackgroundThumb` for `badge`). */
export function WidgetThumb({
  widget,
  live = false,
  badge = false,
  className,
}: {
  widget: Pick<WidgetSummary, "id" | "title" | "sizing" | "preview">;
  live?: boolean;
  badge?: boolean;
  className?: string;
}) {
  const { w, h } = widget.sizing.size;
  const preview = useWidgetPreview(live ? widget.id : null, widget.sizing.size);
  const still = useStill(widget.id, widget.preview);
  const liveSrc = preview.state === "playing" ? pngUrl(preview.png) : null;
  const status: LiveStatus = preview.state === "playing" ? PLAYING : preview;
  return (
    <div className={classes(styles.stage, className)}>
      <div className={styles.footprint} data-empty={!still || undefined} style={{ "--w": w, "--h": h } as CSSProperties}>
        {still && !(live && liveSrc) && <img className={styles.fill} alt={widget.title} src={still} />}
        {live && liveSrc && <img className={classes(styles.fill, styles.live)} alt={widget.title} src={liveSrc} />}
        {live && !badge && <LiveIndicator badge={false} status={status} />}
      </div>
      {live && badge && <PreviewBadge status={status} />}
    </div>
  );
}
