import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";
import { IMAGE_EXTENSIONS, VIDEO_EXTENSIONS } from "./bindings";

/** A file a background can be made from. */
export type DroppedFile = { kind: "image" | "video"; path: string };

/** What's being dragged over the window now: one usable file, or something that won't be taken. */
export type FileDrag = { state: "none" } | { state: "one"; file: DroppedFile } | { state: "refused" };

/** One image or one video, by its extension; anything else, or several files, is null. */
export function droppedFile(paths: string[]): DroppedFile | null {
  const [path] = paths;
  if (paths.length !== 1 || path === undefined) return null;
  const extension = /\.([^.\\/]+)$/.exec(path)?.[1]?.toLowerCase() ?? "";
  if ((IMAGE_EXTENSIONS as readonly string[]).includes(extension)) return { kind: "image", path };
  if ((VIDEO_EXTENSIONS as readonly string[]).includes(extension)) return { kind: "video", path };
  return null;
}

/** Follows files dragged over the window; `onDrop` gets one dropped image or video. */
export function useFileDrop(onDrop: (file: DroppedFile) => void): FileDrag {
  const paths = usePathDrop((dropped) => {
    const file = droppedFile(dropped);
    if (file) onDrop(file);
  });
  if (paths === null) return { state: "none" };
  const file = droppedFile(paths);
  return file ? { state: "one", file } : { state: "refused" };
}

/** The paths of files dragged over the window now, or null; `onDrop` gets every dropped path. Only while `listening`. */
export function usePathDrop(onDrop: (paths: string[]) => void, listening = true): string[] | null {
  const [paths, setPaths] = useState<string[] | null>(null);
  const latest = useRef(onDrop);
  latest.current = onDrop;

  useEffect(() => {
    if (!listening) return;
    let alive = true;
    let stop: (() => void) | null = null;
    void getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        switch (payload.type) {
          case "enter":
            setPaths(payload.paths);
            break;
          case "over":
            break;
          case "leave":
            setPaths(null);
            break;
          case "drop":
            setPaths(null);
            latest.current(payload.paths);
            break;
        }
      })
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
      });
    return () => {
      alive = false;
      stop?.();
      setPaths(null);
    };
  }, [listening]);

  return paths;
}
