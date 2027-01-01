import { useEffect, useState } from "react";
import { commands } from "../bindings";
import type { FileDrag } from "../fileDrop";
import { describeLibraryError } from "../libraryErrors";
import { jpegUrl, type Thumbnail } from "../previews";
import { KIND_NAMES } from "./backgroundKinds";
import { KindIcon, Ring, ThumbnailProblem } from "./Thumbs";
import thumbs from "./Thumbs.module.css";
import styles from "./DropOverlay.module.css";
import { t } from "../texts";

const LOADING: Thumbnail = { state: "loading" };

/** The picture at `path`, fitted to the keyboard. */
function usePicturePreview(path: string): Thumbnail {
  const [shown, setShown] = useState<{ path: string; thumbnail: Thumbnail } | null>(null);
  useEffect(() => {
    let alive = true;
    void commands.previewImage(path).then((result) => {
      if (!alive) return;
      const thumbnail: Thumbnail = result.status === "ok" ? { state: "ready", src: jpegUrl(result.data) } : { state: "failed", reason: describeLibraryError(result.error) };
      setShown({ path, thumbnail });
    });
    return () => {
      alive = false;
    };
  }, [path]);
  return shown && shown.path === path ? shown.thumbnail : LOADING;
}

function PicturePreview({ path }: { path: string }) {
  const thumbnail = usePicturePreview(path);
  switch (thumbnail.state) {
    case "loading":
      return <Ring />;
    case "ready":
      return <img className={thumbs.fill} alt="" src={thumbnail.src} />;
    case "failed":
      return (
        <>
          <KindIcon kind="image" />
          <ThumbnailProblem reason={thumbnail.reason} badge />
        </>
      );
  }
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function dropLabel(kind: "image" | "video" | undefined): string {
  switch (kind) {
    case "image":
      return t("backgrounds.dropToAddImage");
    case "video":
      return t("backgrounds.dropToAddVideo");
    case undefined:
      return t("backgrounds.oneAtATime");
  }
}

/** Over the whole window while files are dragged in: what dropping them will make, or why it won't. */
export function DropOverlay({ drag }: { drag: FileDrag }) {
  const file = drag.state === "one" ? drag.file : null;
  if (drag.state === "none") return null;
  return (
    <div className={styles.overlay} aria-live="polite">
      <div className={styles.zone} data-refused={drag.state === "refused" || undefined}>
        {file && (
          <div className={styles.card}>
            <div className={`${thumbs.background} ${styles.thumb}`}>
              {file.kind === "image" ? <PicturePreview path={file.path} /> : <KindIcon kind={file.kind} />}
              <span className={styles.kind} data-kind={file.kind}>
                {KIND_NAMES[file.kind]}
              </span>
            </div>
            <div className={styles.file}>{fileName(file.path)}</div>
          </div>
        )}
        <div className={styles.label}>{dropLabel(file?.kind)}</div>
      </div>
    </div>
  );
}
