import { useEffect, useState } from "react";
import { create } from "zustand";
import { BUILT_IN_BACKGROUND, BUILT_IN_EFFECT, commands, events, type AppliedLayer, type AppliedPackage, type LayerItem, type LibraryCopy, type Theme } from "./bindings";
import { useDraft } from "./draft";
import { activeTheme, describeError, keyboardProblem, useGlassdeckd } from "./glassdeckd";
import { itemsOf, layerKeySets, stackedLayers, unreadableLayers, useLayers } from "./keyLayers";
import { describeLibraryError } from "./library";
import { refreshWaitingSecrets, useSecrets } from "./secrets";

/** What the library has of each package, once it's been looked for. */
const useLibraryCopies = create<{ [id: string]: LibraryCopy | undefined }>(() => ({}));
let asked = 0;
const answered = new Map<string, number>();

/** Looks at the library's copies again. An older answer never replaces a newer one. */
export async function checkLibrary(ids: string[]) {
  if (ids.length === 0) return;
  const request = ++asked;
  const result = await commands.libraryCopies(ids);
  if (result.status === "error") {
    console.error("comparing the library with the keyboard:", describeLibraryError(result.error));
    return;
  }
  for (const [id, copy] of Object.entries(result.data)) {
    if ((answered.get(id) ?? 0) > request) continue;
    answered.set(id, request);
    useLibraryCopies.setState({ [id]: copy });
  }
}

/** Goes up whenever the library may have changed without an editor saving it. */
const useLibraryChanges = create(() => ({ count: 0 }));
let listening = false;

function listenForLibraryChanges() {
  if (listening) return;
  listening = true;
  const changed = () => useLibraryChanges.setState(({ count }) => ({ count: count + 1 }));
  // A package that works gets this build's API
  void events.packageTried.listen(changed);
  void events.libraryChanged.listen(changed);
  void events.videoUpdate.listen(({ payload }) => {
    if (payload.state === null) changed();
  });
  // Other programs can change files too
  window.addEventListener("focus", changed);
}

/** Goes up each time the library may have changed outside the editor that asks. */
export function useLibraryChangeCount(): number {
  listenForLibraryChanges();
  return useLibraryChanges((s) => s.count);
}

/** Whether applying a package would change the keyboard or what runs on this PC. */
export function needsApplying(copy: LibraryCopy | undefined, applied: AppliedPackage | undefined, connected: boolean): boolean {
  switch (copy?.state) {
    case undefined:
    case "missing":
      return false;
    case "unusable":
      return true;
    case "found":
      return copy.content_hash !== applied?.content_hash || (connected && applied.on_keyboard === false);
  }
}

/** Whether any of these packages needs applying. */
export function useNeedsApplying(ids: string[]): boolean {
  const changes = useLibraryChangeCount();
  const copies = useLibraryCopies();
  const status = useGlassdeckd(({ connection }) => (connection.state === "connected" ? connection.status : null));
  const applied = status?.applied;
  const waiting = useSecrets((s) => s.waiting);
  const used = [...new Set(ids)].filter((id) => id !== BUILT_IN_BACKGROUND && id !== BUILT_IN_EFFECT);
  const key = used.join(" ");
  useEffect(() => {
    void checkLibrary(key.split(" ").filter(Boolean));
  }, [key, changes, applied]);
  useEffect(() => {
    void refreshWaitingSecrets();
  }, []);

  if (!status) return false;
  const connected = status.link.connection.state === "connected";
  return used.some((id) => waiting.includes(id) || needsApplying(copies[id], status.applied.packages.find((a) => a.package === id), connected));
}

/** Also when glassdeckd left the layer out, because it couldn't use the copy that was applied. */
export function layerNeedsApplying(own: LayerItem | undefined, applied: AppliedLayer | undefined): boolean {
  return !applied || (own !== undefined && own.content_hash !== applied.content_hash);
}

/** Whether anything `theme` uses needs applying: its packages, its key layers, or a key set one of those uses. */
export function useThemeNeedsApplying(theme: Theme | null): boolean {
  const listed = useLayers();
  const library = itemsOf(listed);
  const applied = useGlassdeckd(({ connection }) => (connection.state === "connected" ? connection.status.applied.layers : null));
  const layers = theme ? stackedLayers(theme).flatMap((id) => library.find((l) => l.id === id) ?? []) : [];
  const packages = useNeedsApplying(theme ? [...packagesOf(theme), ...layerKeySets(layers.map((l) => l.layer))] : []);
  if (packages || (theme && unreadableLayers(theme, listed).length > 0)) return true;
  return applied !== null && theme !== null && stackedLayers(theme).some((id) => layerNeedsApplying(library.find((l) => l.id === id), applied.find((a) => a.layer === id)));
}

/** The packages a theme names itself. Its layers name more. */
function packagesOf(theme: Theme): string[] {
  const widgets = (theme.widgets ?? []).map((w) => w.package);
  return [theme.background.package, ...widgets, theme.effect?.package, theme.stacks?.controller].filter((id) => id != null);
}

export type ApplyState = "converting" | "set up" | "up to date" | "applying" | "ready";

type ApplyAt = { converting: boolean; needsSetup: boolean; onKeyboard: boolean; unsaved: boolean; changed: boolean; applying: boolean };

/** Whether an Apply to keyboard button can send what it applies. */
export function applyState(at: ApplyAt & { converting: false }): Exclude<ApplyState, "converting">;
export function applyState(at: ApplyAt): ApplyState;
export function applyState(at: ApplyAt): ApplyState {
  if (at.converting) return "converting";
  if (at.needsSetup) return "set up";
  if (at.onKeyboard && !at.unsaved && !at.changed) return "up to date";
  return at.applying ? "applying" : "ready";
}

/**
 * Sends a theme to the keyboard, as the Overview's Apply does; what went wrong, worded for the user.
 */
export function useApplyTheme() {
  const connection = useGlassdeckd((s) => s.connection);
  const [applying, setApplying] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const apply = async (theme: Theme): Promise<boolean> => {
    setApplying(true);
    const result = await commands.applyTheme(theme);
    setApplying(false);
    void refreshWaitingSecrets();
    if (result.status === "ok") {
      setProblem(null);
      return true;
    }
    const error = result.error;
    const keyboard = connection.state === "connected" ? keyboardProblem(connection.status.link.connection) : null;
    switch (error.kind) {
      case "glassdeckd":
        setProblem(keyboard ?? describeError(error.error));
        break;
      case "secrets":
        setProblem("Your secrets couldn't be kept. The app log has the details.");
        break;
      case "library":
        setProblem(describeLibraryError(error.error));
    }
    return false;
  };

  return { apply, applying, problem };
}

/** Where an editor's Apply to keyboard puts its package in the theme. */
export type ThemePlace = "background" | "effect";

/** The package the theme has in `place`, if any. */
export function packageIn(theme: Theme, place: ThemePlace): string | null {
  return place === "background" ? theme.background.package : (theme.effect?.package ?? null);
}

/** The draft with `id` in `place`, keeping that package's chosen options if it was already there. */
export function withPackage(theme: Theme, place: ThemePlace, id: string): Theme {
  if (packageIn(theme, place) === id) return theme;
  const chosen = { package: id, options: {} };
  return place === "background" ? { ...theme, background: chosen } : { ...theme, effect: chosen };
}

/** Puts `id` in `place` in the draft and applies the draft. */
export async function applyIn(place: ThemePlace, id: string, apply: (theme: Theme) => Promise<boolean>): Promise<boolean> {
  const draft = useDraft.getState().draft ?? activeTheme(useGlassdeckd.getState());
  if (!draft) return false;
  const theme = withPackage(draft, place, id);
  useDraft.setState({ draft: theme });
  return apply(theme);
}
