import type { Half, ResourceFile } from "./bindings";

/** Where a dragged tile would go: a folder of either half, by path ("" for its top). */
export type Target = { half: Half; folder: string };
export type Drag = { half: Half; path: string; folder: boolean; x: number; y: number; moved: boolean; over: Target | null };

/** What the resource gallery is busy with, one thing at a time. */
export type GalleryMode =
  | { kind: "browsing" }
  | { kind: "renaming"; path: string; name: string }
  | { kind: "naming"; name: string }
  | { kind: "dragging"; drag: Drag }
  | { kind: "adding_gifs"; half: Half; folder: string; sources: string[] }
  | { kind: "timing"; file: ResourceFile }
  | { kind: "cutting"; file: ResourceFile };

export const BROWSING: GalleryMode = { kind: "browsing" };

export const GALLERY_MOVES: Record<GalleryMode["kind"], readonly GalleryMode["kind"][]> = {
  browsing: ["renaming", "naming", "dragging", "adding_gifs", "timing", "cutting"],
  renaming: ["renaming", "browsing"],
  naming: ["naming", "browsing"],
  dragging: ["dragging", "browsing"],
  adding_gifs: ["adding_gifs", "browsing"],
  timing: ["browsing"],
  cutting: ["browsing"],
};

export function nextMode(current: GalleryMode, next: GalleryMode): GalleryMode {
  if (!GALLERY_MOVES[current.kind].includes(next.kind)) throw new Error(`The resource gallery can't go from ${current.kind} to ${next.kind}`);
  return next;
}
