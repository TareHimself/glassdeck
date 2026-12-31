import { useEffect, useState } from "react";
import { BUILT_IN_BACKGROUND, commands, type BackgroundSummary, type LibraryError, type Sizing, type Unopenable, type UnreadablePackage } from "./bindings";
import { useImportCount } from "./imports";

/** A library command's result, as the bindings give it. */
export type Answer<T> = { status: "ok"; data: T } | { status: "error"; error: LibraryError };

/** The built-in gradient, offered beside the library's backgrounds; it has no folder, so no summary of its own. */
export const BUILT_IN: BackgroundSummary = { id: BUILT_IN_BACKGROUND, title: "Gradient", version: "", kind: "canvas", preview: null, older_api: null };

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

export function describeLibraryError(error: LibraryError): string {
  switch (error.kind) {
    case "invalid_title":
    case "invalid_id":
    case "invalid_size":
    case "invalid_version":
    case "invalid_time":
    case "invalid_resource":
    case "invalid_layer":
    case "invalid_effect":
    case "invalid_secret":
    case "invalid_cut":
    case "bad_image":
    case "not_built":
      return error.reason;
    case "checker_unavailable":
      return "Type checking isn't available. Reinstall the app.";
    case "io":
      return "Something went wrong. The app log has the details.";
    case "already_exists":
      return `A package with the id ${error.id} already exists`;
    case "not_found":
      return `${error.id} isn't in your library.`;
    case "layer_missing":
      return `The layer ${error.id} isn't in your library. Remove it in Key layers, then apply again.`;
    case "bad_video":
      return "That video can't be read.";
    case "still_converting":
      return "Wait for the video to finish converting";
    case "not_a_package":
      return "That file isn't a Glassdeck package.";
    case "not_a_widget":
    case "not_an_effect":
    case "not_a_background":
    case "not_a_layer":
      return `That .deck can't be imported: ${error.reason}`;
    case "changed_on_disk":
      return "It changed after you opened it here.";
    case "deleted_on_disk":
      return "It was deleted after you opened it here.";
    case "unreadable":
      return describeUnreadable({ id: error.id, why: error.why });
  }
}

const UNOPENABLE: Record<Extract<Unopenable, string>, string> = {
  needs_newer_glassdeck: "It needs a newer Glassdeck.",
  manifest_mistake: "Its manifest.json has a mistake.",
  files_unreadable: "Its files can't be read.",
};

export function describeUnreadable({ id, why }: UnreadablePackage): string {
  return `${id} can't be opened. ${typeof why === "string" ? UNOPENABLE[why] : `It has a mistake: ${why.layer_mistake.reason}`}`;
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
