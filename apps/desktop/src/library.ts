import { useEffect, useState } from "react";
import { BUILT_IN_BACKGROUND, commands, type BackgroundSummary, type LibraryError, type Sizing } from "./bindings";
import { useImportCount } from "./imports";
import { t } from "./texts";

/** A library command's result, as the bindings give it. */
export type Answer<T> = { status: "ok"; data: T } | { status: "error"; error: LibraryError };

/** The built-in gradient, offered beside the library's backgrounds; it has no folder, so no summary of its own. */
export const BUILT_IN: BackgroundSummary = { id: BUILT_IN_BACKGROUND, title: t("library.gradient"), version: "", kind: "canvas", preview: null, older_api: null };

/** Whether the PC can draw it for the keyboard: only the user's own canvases. */
export const canRunOnHost = ({ id, kind }: BackgroundSummary) => kind === "canvas" && id !== BUILT_IN_BACKGROUND;

/** The built-in gradient, with its still once it's drawn. */
export function useBuiltInBackground(): BackgroundSummary {
  const [builtIn, setBuiltIn] = useState<BackgroundSummary>(BUILT_IN);
  useEffect(() => {
    void commands.builtInStill().then((r) => r.status === "ok" && setBuiltIn({ ...BUILT_IN, preview: r.data }));
  }, []);
  return builtIn;
}

export function sizeLabel(sizing: Sizing): string {
  const { w, h } = sizing.size;
  return `${w}×${h}`;
}

/** Lowercase, with runs of anything else as one `-`, as PackageId::from_name makes it. */
export function slug(title: string): string {
  return title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/** A library list as a page holds it: `L` is what the list command answers with. */
export type Listed<L> = { state: "loading" } | ({ state: "ready" } & L) | { state: "failed"; error: LibraryError };

/** What `list` answers, read when the page opens, after an import, and again on `reload`. */
export function useListed<L>(list: () => Promise<Answer<L>>) {
  const [library, setLibrary] = useState<Listed<L>>({ state: "loading" });
  const reload = async () => {
    const result = await list();
    setLibrary(result.status === "ok" ? { state: "ready", ...result.data } : { state: "failed", error: result.error });
  };
  const imports = useImportCount();
  useEffect(() => {
    void reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [imports]);
  return { library, reload };
}
